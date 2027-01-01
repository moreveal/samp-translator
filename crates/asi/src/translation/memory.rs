//! Server-local, opt-out memory for final incoming model answers.
//! The session thread owns the index. Only the background thread opens files.
#[path = "memory/book.rs"]
mod book;
#[path = "memory/disk.rs"]
mod disk;
#[path = "memory/events.rs"]
mod events;
#[path = "memory/io.rs"]
mod io;
#[path = "memory/scope.rs"]
mod scope;
pub(crate) use scope::{dialog, reset_history};

use crate::contract::Field;
use book::Key;
use samp_text::Document;
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};

enum Command {
    Read(Key),
    Record(Key, String),
    Remove(Key),
    Control(u32),
}

enum Update {
    Reset,
    Index {
        part: u8,
        keys: Vec<Key>,
        hot: Vec<(Key, String)>,
    },
    Read(Key, Option<String>),
    Stats {
        enabled: bool,
        here: u32,
        total: u32,
        error: bool,
    },
}

const PARTS: usize = disk::PARTS as usize;
const READ_TIMEOUT: Duration = Duration::from_millis(40);
const RECENT_BYTES: usize = 256 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct Menu {
    session: u64,
    action: u32,
    stats: [u32; 6],
}
static MENU: Mutex<Menu> = Mutex::new(Menu {
    session: 0,
    action: 0,
    stats: [0; 6],
});

// Native UI may be on a different thread. No file activity or waiting for the
// session loop here. In particular a click cannot follow a server change.
#[unsafe(no_mangle)]
unsafe extern "C" fn translation_cache(action: u32, out: *mut u32) -> u32 {
    if out.is_null() {
        return 0;
    }
    let Ok(mut menu) = MENU.try_lock() else {
        return 0;
    };
    if (1..=4).contains(&action) && menu.session != 0 && menu.stats[5] >= 2 && menu.action == 0 {
        menu.action = action;
        menu.stats[5] = 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(menu.stats.as_ptr(), out, 6);
    }
    (menu.session != 0).into()
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const {RefCell::new(None)};
}

fn with<T>(f: impl FnOnce(&mut Session) -> T) -> Option<T> {
    SESSION.with(|s| s.borrow_mut().as_mut().map(f))
}

struct Frame {
    surface: u16,
    doc: Key,
    scope: scope::Scope,
}

#[derive(Clone, Copy)]
pub(crate) struct Ticket {
    epoch: u64,
    surface: u16,
    doc: Key,
    key: Key,
    history: Option<Key>,
}

impl Ticket {
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.epoch == other.epoch && self.key == other.key
    }
    pub(crate) fn current(&self) -> bool {
        self.history.is_none_or(|h| h == scope::history())
    }
    fn event(&self) -> Key {
        let mut h = Sha256::new();
        h.update(self.doc);
        h.update(self.key);
        h.finalize().into()
    }
    pub(crate) fn record(self, value: &str, hit: bool) {
        // Online queues verify the history at dispatch. A subsequent incoming
        // line cannot change the context that the provider already received.
        with(|s| s.record(self, value, hit));
    }
    pub(crate) fn reject(self) {
        with(|s| {
            if s.epoch != self.epoch {
                return;
            }
            s.remove(self.key);
            let _ = s.tx.try_send(Command::Remove(self.key));
        });
    }
    pub(crate) fn lookup(self) -> Lookup {
        with(|s| {
            if s.epoch == self.epoch {
                s.lookup(self.key)
            } else {
                Lookup::Miss
            }
        })
        .unwrap_or(Lookup::Miss)
    }
}

pub(crate) enum Lookup {
    Miss,
    Pending,
    Hit(String),
}

#[derive(Default)]
struct Part {
    loaded: bool,
    // Sorted, immutable between flushes. A hash hit is still revalidated
    // using the current typed query before any answer reaches presentation.
    keys: Vec<Key>,
    hot: HashMap<Key, String>,
}

struct Session {
    id: u64,
    epoch: u64,
    tx: SyncSender<Command>,
    rx: Receiver<Update>,
    task: thread::JoinHandle<()>,
    parts: [Part; PARTS],
    pending: HashMap<Key, Instant>,
    credited: HashMap<Key, Instant>,
    cold: crate::service::cache::Answers,
    events: events::Events,
    recent: VecDeque<(Ticket, String)>,
    recent_bytes: usize,
    frame: Option<Frame>,
    revision: u64,
    stats: [u32; 6],
    barrier: bool,
    started: Instant,
}

fn part(key: &Key) -> usize {
    usize::from(key[0]) % PARTS
}
fn key_string(key: &Key) -> String {
    use std::fmt::Write;
    let mut name = String::with_capacity(64);
    for b in key {
        let _ = write!(name, "{b:02x}");
    }
    name
}

impl Session {
    fn start(dir: PathBuf) -> Option<Self> {
        let (tx, requests) = mpsc::sync_channel(256);
        let (responses, rx) = mpsc::sync_channel(PARTS + 1);
        let task = thread::Builder::new()
            .name("translation cache".into())
            .spawn(move || io::run(dir, requests, responses))
            .ok()?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        Some(Self {
            id,
            epoch: id,
            tx,
            rx,
            task,
            parts: Default::default(),
            pending: Default::default(),
            credited: Default::default(),
            cold: Default::default(),
            events: Default::default(),
            recent: VecDeque::new(),
            recent_bytes: 0,
            frame: None,
            revision: 0,
            stats: [0, 0, 0, 0, 0, 1],
            barrier: false,
            started: Instant::now(),
        })
    }
    fn reset(&mut self) {
        self.epoch = NEXT.fetch_add(1, Ordering::Relaxed);
        self.parts = Default::default();
        self.pending.clear();
        self.credited.clear();
        self.recent.clear();
        self.recent_bytes = 0;
        self.frame = None;
        self.events = Default::default();
        self.cold.clear();
        self.stats = [0, 0, 0, 0, 0, 1];
        self.revision = self.revision.wrapping_add(1);
    }
    fn record(&mut self, t: Ticket, value: &str, hit: bool) {
        if self.epoch != t.epoch || self.stats[0] == 0 || value.len() > 32768 || self.barrier {
            return;
        }
        let now = Instant::now();
        if !self.events.observe(t.surface, t.event(), now) {
            return;
        }
        if hit {
            self.stats[3] = self.stats[3].saturating_add(1);
        }
        // A fast HUD counter can generate thousands of distinct documents
        // backed by one answer. Avoid copying it into every disk checkpoint.
        if self
            .credited
            .get(&t.key)
            .is_some_and(|time| now.duration_since(*time) < book::DEBOUNCE_TIME)
        {
            return;
        }
        if self.credited.len() >= 2048 {
            self.credited.clear(); // Book also enforces the debounce across checkpoints.
        }
        if self
            .tx
            .try_send(Command::Record(t.key, value.to_owned()))
            .is_ok()
            && self.credited.len() < 2048
        {
            self.credited.insert(t.key, now);
        }
        // The chat display history bypasses the pipeline on repeated deliveries.
        // Keep only recent validated answers to credit a new native event.
        if t.surface == 1 {
            if let Some(i) = self
                .recent
                .iter()
                .position(|(r, _)| r.matches(&t) && r.doc == t.doc)
            {
                self.recent_bytes -= self.recent.remove(i).unwrap().1.len();
            }
            self.recent_bytes += value.len();
            self.recent.push_back((t, value.to_owned()));
            while self.recent.len() > crate::client::KEEP || self.recent_bytes > RECENT_BYTES {
                self.recent_bytes -= self.recent.pop_front().unwrap().1.len();
            }
        }
    }
    fn remove(&mut self, key: Key) {
        let p = &mut self.parts[part(&key)];
        if let Ok(i) = p.keys.binary_search(&key) {
            p.keys.remove(i);
        }
        p.hot.remove(&key);
        self.cold.remove(&key_string(&key));
    }
    fn lookup(&mut self, key: Key) -> Lookup {
        let p = &self.parts[part(&key)];
        if !p.loaded && self.stats[5] == 1 && !self.barrier && self.started.elapsed() < READ_TIMEOUT
        {
            return Lookup::Pending;
        }
        if self.stats[0] == 0 || self.barrier {
            return Lookup::Miss;
        }
        if let Some(value) = p.hot.get(&key) {
            return Lookup::Hit(value.clone());
        }
        if p.keys.binary_search(&key).is_err() {
            return Lookup::Miss;
        }
        if let Some(v) = self.cold.get(&key_string(&key)) {
            return Lookup::Hit(v.clone());
        }
        if self.pending.contains_key(&key) {
            return Lookup::Pending;
        }
        if self.pending.len() >= 128 || self.tx.try_send(Command::Read(key)).is_err() {
            return Lookup::Miss;
        }
        self.pending.insert(key, Instant::now());
        Lookup::Pending
    }
    fn poll(&mut self) {
        if let Ok(mut menu) = MENU.try_lock()
            && menu.session == self.id
            && menu.action != 0
        {
            match self.tx.try_send(Command::Control(menu.action)) {
                Ok(()) => {
                    menu.action = 0;
                    self.reset();
                    self.barrier = true;
                }
                Err(mpsc::TrySendError::Disconnected(_)) => {
                    menu.action = 0;
                    self.stats[5] = 3;
                }
                _ => {}
            }
        }
        for _ in 0..32 {
            let update = match self.rx.try_recv() {
                Ok(m) => m,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if self.stats[5] != 3 {
                        self.reset();
                        self.stats[5] = 3;
                    }
                    break;
                }
            };
            if self.barrier {
                if matches!(update, Update::Reset) {
                    self.barrier = false;
                }
                continue;
            }
            match update {
                Update::Reset => {}
                Update::Index {
                    part,
                    mut keys,
                    hot,
                } => {
                    // Only enabled servers send indexes. Early partitions
                    // can serve hits while the worker is opening the rest.
                    self.stats[0] = 1;
                    keys.sort_unstable();
                    self.parts[usize::from(part)] = Part {
                        loaded: true,
                        keys,
                        hot: hot.into_iter().collect(),
                    };
                }
                Update::Read(k, v) => {
                    if self.pending.remove(&k).is_none() {
                        continue;
                    }
                    if let Some(value) = v {
                        self.cold.insert(key_string(&k), value);
                    } else {
                        self.remove(k);
                    }
                    self.revision = self.revision.wrapping_add(1);
                }
                Update::Stats {
                    enabled,
                    here,
                    total,
                    error,
                } => {
                    let n = self.parts.iter().map(|p| p.keys.len()).sum::<usize>();
                    if self.stats[5] == 1 {
                        self.revision = self.revision.wrapping_add(1);
                    }
                    self.stats = [
                        enabled.into(),
                        here,
                        total,
                        self.stats[3],
                        n as u32,
                        if error { 3 } else { 2 },
                    ];
                }
            }
        }
        if self.stats[5] == 1 && self.revision == 0 && self.started.elapsed() >= READ_TIMEOUT {
            self.revision = 1;
        }
        if !self.pending.is_empty() {
            let expired: Vec<_> = self
                .pending
                .iter()
                .filter(|(_, t)| t.elapsed() >= READ_TIMEOUT)
                .map(|(k, _)| *k)
                .collect();
            for key in expired {
                self.pending.remove(&key);
                self.remove(key);
                self.revision = self.revision.wrapping_add(1);
            }
        }
        if let Ok(mut menu) = MENU.try_lock()
            && menu.session == self.id
            && menu.action == 0
        {
            menu.stats = self.stats;
        }
    }
}

pub(crate) struct Connection(Option<u64>);
impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(id) = self.0 {
            if let Ok(mut menu) = MENU.lock()
                && menu.session == id
            {
                *menu = Menu::default();
            }
            let session = SESSION.with(|cell| cell.borrow_mut().take());
            if let Some(Session { tx, rx, task, .. }) = session {
                drop(tx);
                drop(rx);
                let _ = task.join();
            }
        }
    }
}

pub(crate) fn connect(dir: Option<&Path>, addr: Option<SocketAddr>) -> Connection {
    let Some(s) = dir.zip(addr).and_then(|(d, a)| {
        Session::start(crate::preferences::endpoint(d, a).with_file_name("cache"))
    }) else {
        return Connection(None);
    };
    let id = s.id;
    if let Ok(mut menu) = MENU.lock() {
        *menu = Menu {
            session: id,
            stats: s.stats,
            action: 0,
        };
    }
    SESSION.with(|v| *v.borrow_mut() = Some(s));
    Connection(Some(id))
}

pub(crate) fn tick() {
    with(Session::poll);
}
pub(crate) fn revision() -> u64 {
    with(|s| s.revision).unwrap_or_default()
}
pub(crate) fn reset_dialog() {
    with(|s| s.events.reset_surface(2));
}

pub(crate) fn renew(surface: u16, doc: &Document) {
    with(|s| {
        if surface != 1 || s.recent.is_empty() {
            return;
        }
        let id: Key = Sha256::digest(doc.raw()).into();
        for (t, text) in &s.recent {
            if t.doc == id && t.current() {
                s.events.renew(surface, t.event());
                if s.events.observe(surface, t.event(), Instant::now()) {
                    let _ = s.tx.try_send(Command::Record(t.key, text.clone()));
                }
            }
        }
    });
}

pub(crate) struct FrameGuard(Option<Frame>);
impl Drop for FrameGuard {
    fn drop(&mut self) {
        with(|s| s.frame = self.0.take());
    }
}

pub(crate) fn frame(
    surface: u16,
    doc: &Document,
    field: Option<Field>,
    live: bool,
) -> Option<FrameGuard> {
    with(|s| {
        let old = s.frame.take();
        if !live
            && !s.barrier
            && (s.stats[0] != 0 || s.stats[5] == 1)
            && let Some(scope) = scope::Scope::new(surface, field, doc)
        {
            s.frame = Some(Frame {
                scope,
                surface,
                doc: Sha256::digest(doc.raw()).into(),
            });
        }
        FrameGuard(old)
    })
}

pub(crate) fn ticket(route: &Key, llm: bool, field: Option<Field>, key: &str) -> Option<Ticket> {
    with(|s| {
        let f = s.frame.as_mut()?;
        f.scope.set_field(field);
        Some(Ticket {
            epoch: s.epoch,
            surface: f.surface,
            doc: f.doc,
            key: f.scope.key(route, llm, key)?,
            history: if llm { f.scope.history() } else { None },
        })
    })
    .flatten()
}

#[cfg(test)]
#[path = "memory/tests.rs"]
mod tests;
