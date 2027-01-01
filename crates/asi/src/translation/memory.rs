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
    Record(Key, String, String),
    Attach(Key, String),
    Remove(Key),
    Control(u32),
    Browse(browser::Request),
}

enum Update {
    Reset,
    Index {
        part: u8,
        keys: Vec<Key>,
        missing: Vec<Key>,
        hot: Vec<(Key, String)>,
    },
    Read(Key, Option<String>),
    Stats {
        assisted: bool,
        enabled: bool,
        here: u32,
        total: u32,
        error: bool,
    },
}

const PARTS: usize = disk::PARTS as usize;
const READ_TIMEOUT: Duration = Duration::from_millis(40);
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct Menu {
    assisted: bool,
    choice: Option<std::sync::Arc<Replay>>,
    browser: browser::Browser,
    expired: bool,
    session: u64,
    action: u32,
    stats: [u32; 6],
}
static MENU: Mutex<Menu> = Mutex::new(Menu {
    session: 0,
    assisted: false,
    choice: None,
    browser: browser::Browser::new(),
    expired: false,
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
    if (1..=6).contains(&action) && menu.session != 0 && menu.stats[5] >= 2 && menu.action == 0 {
        menu.action = action;
        menu.stats[5] = 1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(menu.stats.as_ptr(), out, 6);
    }
    (menu.session != 0).into()
}

#[path = "memory/browser.rs"]
mod browser;

pub(crate) fn assisted() -> bool {
    with(|s| s.assisted && !s.barrier).unwrap_or(false)
}
impl Ticket {
    pub(crate) fn repeat(self) -> bool {
        with(|s| {
            if s.repeat.as_ref().is_some_and(|(r, _)| r.matches(self)) {
                let (r, _) = s.repeat.take().unwrap();
                if r.bound != self.key {
                    s.revoke(r.bound);
                }
                if r.ticket.key != self.key {
                    if r.ticket.key != r.bound {
                        s.revoke(r.ticket.key);
                    }
                    s.revoke(self.key);
                }
                s.retrying = Some(r);
                return true;
            }
            false
        })
        .unwrap_or(false)
    }
}

thread_local! {
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
    static SESSION: RefCell<Option<Session>> = const {RefCell::new(None)};
}

fn with<T>(f: impl FnOnce(&mut Session) -> T) -> Option<T> {
    SESSION.with(|s| s.borrow_mut().as_mut().map(f))
}

#[derive(Clone, Copy)]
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
    base: Key,
    generation: u64,
}

impl Ticket {
    pub(crate) fn at_dispatch(mut self) -> Self {
        if self.history.is_some() {
            let history = scope::history();
            self.history = Some(history);
            self.key = self.base;
            self = self.bind(history);
        }
        self
    }

    pub(crate) fn bind(mut self, context: Key) -> Self {
        self.key = scope::bind(self.key, context);
        self
    }
    pub(crate) fn stale(self) -> bool {
        with(|s| {
            s.epoch != self.epoch
                || s.revoked
                    .get(&self.key)
                    .is_some_and(|r| *r > self.generation)
        })
        .unwrap_or(self.epoch != 0)
    }
    pub(crate) fn corrected(self) -> bool {
        with(|s| s.revoked.contains_key(&self.key)).unwrap_or(false)
    }
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.epoch == other.epoch
            && self.key == other.key
            && (self.generation == other.generation
                || with(|s| {
                    s.revoked
                        .get(&self.key)
                        .is_none_or(|rev| *rev <= self.generation.min(other.generation))
                })
                .unwrap_or(true))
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
    pub(crate) fn record(self, source: &str, value: &str, hit: bool) {
        // Online queues verify the history at dispatch. A subsequent incoming
        // line cannot change the context that the provider already received.
        let retry = with(|s| {
            s.record(self, source, value, hit);
            if s.retrying.as_ref().is_some_and(|r| r.matches(self) && r.query == source)
                && s.revoked.get(&self.key).is_none_or(|v| *v <= self.generation)
            {
                return s.retrying.take();
            }
            None
        }).flatten();
        if let Some(r) = retry {
            // A closed window will not draw again to update the menu.
            let _guard = FrameGuard(FRAME.replace(Some(r.frame)));
            let mut shown = self;
            shown.key = self.history.map_or(self.base, |h| scope::bind(self.base, h));
            shown.offer(source, value, self);
            if self.surface == 32 {
                // Invalidate the document's exact answers only after the
                // requested replacement passed the worker's final checks.
                crate::surfaces::refresh_cef();
            }
        }
    }
    pub(crate) fn reject(self) {
        with(|s| {
            if s.epoch != self.epoch {
                return;
            }
            s.revoke(self.key);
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
    missing: std::collections::HashSet<Key>,
}

struct Session {
    id: u64,
    epoch: u64,
    tx: SyncSender<Command>,
    rx: Receiver<Update>,
    task: thread::JoinHandle<()>,
    parts: [Part; PARTS],
    pending: HashMap<Key, Instant>,
    cold: crate::service::cache::Answers,
    events: events::Events,
    recent: VecDeque<Ticket>,
    warm: [crate::service::cache::Answers; 2],
    revision: u64,
    stats: [u32; 6],
    barrier: bool,
    credit: u64,
    assisted: bool,
    repeat: Option<(std::sync::Arc<Replay>, Instant)>,
    retrying: Option<std::sync::Arc<Replay>>,
    deferred: VecDeque<Command>,
    revoked: HashMap<Key, u64>,
    generation: u64,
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
            cold: Default::default(),
            events: Default::default(),
            recent: VecDeque::new(),
            warm: Default::default(),
            revision: 0,
            stats: [0, 0, 0, 0, 0, 1],
            barrier: false,
            credit: 0,
            assisted: false,
            repeat: None,
            retrying: None,
            deferred: Default::default(),
            revoked: Default::default(),
            generation: 0,
            started: Instant::now(),
        })
    }
    fn reset(&mut self) {
        self.credit = 0;
        self.repeat = None;
        self.retrying = None;
        self.epoch = NEXT.fetch_add(1, Ordering::Relaxed);
        self.parts = Default::default();
        self.pending.clear();
        self.recent.clear();
        self.warm = Default::default();
        self.events = Default::default();
        self.cold.clear();
        self.stats = [0, 0, 0, 0, 0, 1];
        self.revision = self.revision.wrapping_add(1);
    }
    fn record(&mut self, t: Ticket, source: &str, value: &str, hit: bool) {
        if self.revoked.get(&t.key).is_some_and(|g| *g > t.generation) {
            return;
        }
        if self.epoch != t.epoch || self.stats[0] == 0 || value.len() > 32768 || self.barrier {
            return;
        }
        let fresh = self.events.observe(t.surface, t.event(), Instant::now());
        let missing = self.parts[part(&t.key)].missing.remove(&t.key);
        if hit {
            if missing {
                self.write(Command::Attach(
                    t.key,
                    crate::online::visible_key(source).into_owned(),
                ));
            }
            if fresh {
                self.stats[3] = self.stats[3].saturating_add(1);
            }
        } else {
            // Only independent model completions can extend the lifetime.
            self.warm[usize::from(t.surface == 1)].insert(key_string(&t.key), value.to_owned());
            self.write(Command::Record(
                t.key,
                crate::online::visible_key(source).into_owned(),
                value.to_owned(),
            ));
        }
        if fresh && t.surface == 1 {
            if self.recent.len() == crate::client::KEEP {
                self.recent.pop_front();
            }
            self.recent.push_back(t);
        }
    }
    fn revoke(&mut self, key: Key) {
        self.generation += 1;
        self.revoked.insert(key, self.generation);
        self.revision = self.revision.wrapping_add(1);
        self.remove(key);
        if self.stats[0] != 0 {
            self.write(Command::Remove(key));
        }
    }
    fn remove(&mut self, key: Key) {
        let p = &mut self.parts[part(&key)];
        if let Ok(i) = p.keys.binary_search(&key) {
            p.keys.remove(i);
        }
        p.hot.remove(&key);
        self.cold.remove(&key_string(&key));
        for cache in &mut self.warm {
            cache.remove(&key_string(&key));
        }
        self.pending.remove(&key);
        self.recent.retain(|t| t.key != key);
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
        if let Some(value) = self.warm[usize::from(part(&key) < 4)].get(&key_string(&key)) {
            return Lookup::Hit(value.clone());
        }
        if self.revoked.contains_key(&key) {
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
    fn write(&mut self, command: Command) {
        if self.deferred.is_empty() {
            if let Err(e) = self.tx.try_send(command) {
                match e {
                    mpsc::TrySendError::Full(c) => self.deferred.push_back(c),
                    _ => self.stats[5] = 3,
                }
            }
        } else if self.deferred.len() < 256 || matches!(command, Command::Remove(_)) {
            self.deferred.push_back(command);
        } else {
            self.stats[5] = 3;
        }
    }
    fn poll(&mut self) {
        while let Some(c) = self.deferred.pop_front() {
            if let Err(mpsc::TrySendError::Full(c)) = self.tx.try_send(c) {
                self.deferred.push_front(c);
                break;
            }
        }
        if let Ok(mut menu) = MENU.try_lock()
            && menu.session == self.id
        {
            menu.assisted = self.assisted;
            if let Some((key, bound)) = menu.browser.remove.take() {
                self.revoke(key);
                if key != bound {
                    self.revoke(bound);
                }
                menu.browser.forget(key, bound);
            }
            if self.deferred.is_empty()
                && let Some(request) = menu.browser.request.take()
            {
                if let Err(mpsc::TrySendError::Full(Command::Browse(req))) =
                    self.tx.try_send(Command::Browse(request))
                {
                    menu.browser.request = Some(req);
                }
            }
            if let Some(k) = menu.choice.take() {
                self.retrying = None;
                self.repeat = Some((k, Instant::now()));
                self.revision = self.revision.wrapping_add(1);
            }
            if self
                .repeat
                .as_ref()
                .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(3))
            {
                self.repeat = None;
                menu.browser.cancel_retry();
                menu.expired = true;
            }
        }
        if let Ok(mut menu) = MENU.try_lock()
            && menu.session == self.id
            && self.deferred.is_empty()
            && menu.action != 0
        {
            match self.tx.try_send(Command::Control(menu.action)) {
                Ok(()) => {
                    menu.action = 0;
                    menu.browser = browser::Browser::new();
                    self.repeat = None;
                    self.revoked.clear();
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
                    missing,
                    hot,
                } => {
                    // Only enabled servers send indexes. Early partitions
                    // can serve hits while the worker is opening the rest.
                    self.stats[0] = 1;
                    keys.sort_unstable();
                    self.parts[usize::from(part)] = Part {
                        loaded: true,
                        keys,
                        missing: missing.into_iter().collect(),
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
                    assisted,
                    enabled,
                    here,
                    total,
                    error,
                } => {
                    self.assisted = assisted;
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
            if let Some(Session {
                tx,
                rx,
                task,
                deferred,
                ..
            }) = session
            {
                drop(rx);
                for command in deferred {
                    let _ = tx.send(command);
                }
                drop(tx);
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
            ..Default::default()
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
        for t in &s.recent {
            if t.doc == id && t.current() {
                s.events.renew(surface, t.event());
            }
        }
    });
}

// Keep the exact model input, including alignment markers, in the bounded
// recent list. Never reconstruct a request from the menu's display string.
struct Replay {
    frame: Frame,
    ticket: Ticket,
    bound: Key,
    query: String,
}

impl Replay {
    fn matches(&self, t: Ticket) -> bool {
        self.ticket.epoch == t.epoch && self.ticket.surface == t.surface
            && self.ticket.doc == t.doc && self.ticket.base == t.base
    }
}

pub(crate) fn retry_chat(doc: &Document) -> bool {
    with(|s| s.repeat.as_ref().is_some_and(|(r, _)| {
        r.ticket.surface == 1 && r.ticket.doc == Key::from(Sha256::digest(doc.raw()))
    })).unwrap_or(false)
}

// A visible draw gets first choice, including the normal template correction
// path. A closed surface can still use its existing incoming worker.
pub(crate) fn retry_recent(service: &mut crate::service::Service, enabled: u32) {
    use crate::pipeline::Engine;
    let Some(r) = with(|s| s.repeat.as_ref().map(|(r, _)| r.clone())).flatten() else { return };
    let surface = r.ticket.surface;
    let bit = match surface {
        16 => crate::compat::SCREEN_TEXT_OFF,
        32 => crate::compat::CEF_OFF,
        256 => crate::surfaces::OBJECT_TEXT,
        _ => u32::from(surface),
    };
    if enabled & bit == 0 || r.ticket.stale() { return; }
    let worker = match service.paths.get_mut(&surface) {
        Some(path) => path.as_mut(),
        None => service,
    };
    if !worker.available() || worker.awaiting_row(&r.query)
        || r.frame.scope.base(&worker.memory_route, worker.memory_llm(), &r.query) != Some(r.ticket.base)
    {
        return;
    }
    let previous = (worker.selected, worker.field);
    worker.selected = surface;
    worker.field = r.frame.scope.field;
    let _frame = FrameGuard(FRAME.replace(Some(r.frame)));
    let _ = worker.query(&r.query, false);
    (worker.selected, worker.field) = previous;
}

pub(crate) struct FrameGuard(Option<Frame>);
impl Drop for FrameGuard {
    fn drop(&mut self) {
        FRAME.replace(self.0.take());
    }
}

pub(crate) fn frame(surface: u16, doc: &Document, field: Option<Field>, live: bool) -> FrameGuard {
    let next = if live {
        None
    } else {
        scope::Scope::new(surface, field, doc).map(|scope| Frame {
            scope,
            surface,
            doc: Sha256::digest(doc.raw()).into(),
        })
    };
    FrameGuard(FRAME.replace(next))
}

pub(crate) fn ticket(route: &Key, llm: bool, field: Option<Field>, key: &str) -> Option<Ticket> {
    let epoch = with(|s| s.epoch).unwrap_or_default();
    if epoch == 0 && !llm {
        return None;
    }
    FRAME.with_borrow_mut(|frame| {
        let f = frame.as_mut()?;
        f.scope.set_field(field);
        let base = f.scope.base(route, llm, key)?;
        Some(
            Ticket {
                base,
                generation: with(|s| s.generation).unwrap_or_default(),
                epoch,
                surface: f.surface,
                doc: f.doc,
                key: base,
                history: if llm { f.scope.history() } else { None },
            }
            .at_dispatch(),
        )
    })
}

#[cfg(test)]
#[path = "memory/tests.rs"]
mod tests;

// One reservation covers the schema, example, prompt and short verdict.
// Only provider-reported usage of unassisted jobs earns credit.
pub(crate) fn earn(tokens: u64) {
    with(|s| {
        if s.assisted && !s.barrier {
            s.credit = s.credit.saturating_add(tokens.min(65536) * 2).min(5 * 8192);
        }
    });
}
pub(crate) fn reserve() -> bool {
    with(|s| {
        if s.assisted && !s.barrier && s.credit >= 5 * 1536 {
            s.credit -= 5 * 1536;
            true
        } else {
            false
        }
    })
    .unwrap_or(false)
}
pub(crate) fn sample_removed(key: Key) -> bool {
    with(|s| s.revoked.contains_key(&key)).unwrap_or(false)
}
pub(crate) fn sample(key: Key) -> Option<[String; 2]> {
    with(|s| match s.lookup(key) {
        Lookup::Hit(text) => serde_json::from_str(&text).ok(),
        _ => None,
    })
    .flatten()
}
pub(crate) fn save_sample(key: Key, value: &[String; 2]) {
    with(|s| {
        if s.stats[0] != 0 && s.assisted && !s.barrier {
            if let Ok(text) = serde_json::to_string(value) {
                s.warm[usize::from(part(&key) < 4)].insert(key_string(&key), text.clone());
                s.write(Command::Record(key, String::new(), text));
            }
        }
    });
}
pub(crate) fn epoch() -> u64 {
    with(|s| s.epoch).unwrap_or_default()
}

pub(crate) fn drop_sample(key: Key) {
    with(|s| {
        if s.assisted && !s.barrier {
            s.remove(key);
            if s.stats[0] != 0 {
                s.write(Command::Remove(key));
            }
        }
    });
}
