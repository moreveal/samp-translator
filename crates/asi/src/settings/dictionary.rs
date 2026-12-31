//! Per-endpoint command notes. Model output never becomes a game action.
use crate::{preferences, service::Service, view::MODES};
use samp_text::{Document, Kind, Page};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::{CStr, CString, c_char},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
#[path = "dictionary/translation.rs"]
mod translation;
pub use translation::Translator;

#[derive(Default, Clone, Serialize, Deserialize)]
struct Book {
    enabled: bool,
    #[serde(default)]
    engine: usize,
    rows: BTreeMap<String, [String; 2]>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    icons: BTreeMap<String, u8>,
    #[serde(default)]
    hidden: BTreeSet<String>,
}
#[derive(Default)]
struct State {
    profile: u32,
    epoch: u64,
    revision: u32,
    path: Option<PathBuf>,
    book: Book,
    pending: Option<(usize, usize)>,
    review: Option<translation::Review>,
    progress: u8,
    translating: bool,
    error: bool,
    claimed: BTreeMap<String, Instant>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);
fn clean(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
fn command(s: &str) -> bool {
    clean(s, 64)
        && Document::new(s.as_bytes(), Page::Utf8, &[])
            .is_ok_and(|doc| doc.spans().eq([(Kind::Command, s)]))
}
fn names(keys: &[String]) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    for key in keys.iter().filter(|s| s.contains('/')) {
        let text = key.trim_start_matches('\x1e').replace('\x1f', "");
        if let Ok(doc) = Document::new(text.as_bytes(), Page::Utf8, &[]) {
            for (kind, token) in doc.spans() {
                if kind == Kind::Command && clean(token, 64) {
                    result.insert(token.to_owned());
                }
            }
        }
    }
    result
}
impl State {
    fn needed(&self, name: &str, now: Instant) -> bool {
        self.book.enabled
            && self.book.rows.len() + self.book.hidden.len() < 2048
            && !self.book.rows.contains_key(name)
            && !self.book.hidden.contains(name)
            && self.claimed.get(name).is_none_or(|until| *until <= now)
    }

    // One claim covers the normal translation and the delayed chat listener.
    // An unanswered request can be retried on a later observation.
    fn claim(&mut self, keys: &[String], now: Instant) -> Option<u64> {
        if !self.book.enabled {
            return None;
        }
        self.claimed.retain(|_, until| *until > now);
        let mut requested = false;
        for name in names(keys) {
            if self.claimed.len() >= 2048 {
                break;
            }
            if self.needed(&name, now) {
                self.claimed.insert(name, now + Duration::from_secs(90));
                requested = true;
            }
        }
        requested.then_some(self.epoch)
    }

    fn open(path: Option<PathBuf>, profile: u32, epoch: u64) -> Self {
        let mut st = Self {
            path,
            profile,
            epoch,
            revision: 1,
            ..Default::default()
        };
        if let Some(path) = &st.path
            && path.exists()
        {
            if let Some(book) = std::fs::read(path)
                .ok()
                .filter(|b| b.len() <= 2_000_000)
                .and_then(|b| serde_json::from_slice::<Book>(&b).ok())
                .filter(|b| {
                    b.engine < 49
                        && b.rows.len() + b.hidden.len() <= 2048
                        && b.rows
                            .iter()
                            .all(|(k, [c, d])| command(k) && clean(c, 96) && clean(d, 256))
                })
            {
                st.book = book;
            } else {
                st.path = None;
                st.error = true;
            }
        }
        st
    }
    fn save(&mut self, mut book: Book) -> bool {
        let Some(path) = &self.path else { return false };
        let categories: BTreeSet<_> = book.rows.values().map(|v| &v[0]).collect();
        book.icons.retain(|name, _| categories.contains(name));
        if book.rows.len() + book.hidden.len() > 2048
            || preferences::save(path, &serde_json::to_string(&book).unwrap()).is_err()
        {
            self.error = true;
            return false;
        }
        self.book = book;
        self.revision = self.revision.wrapping_add(1);
        self.error = false;
        true
    }
    fn add(&mut self, epoch: u64, keys: &[String], entries: Vec<[String; 3]>) {
        if self.epoch != epoch || !self.book.enabled || entries.is_empty() {
            return;
        }
        let allowed = names(keys);
        let mut book = self.book.clone();
        for [name, category, description] in entries {
            if book.rows.len() + book.hidden.len() >= 2048 {
                break;
            }
            if allowed.contains(&name)
                && !book.hidden.contains(&name)
                && clean(&category, 96)
                && clean(&description, 256)
                && description.split_whitespace().count() <= 4
            {
                book.rows.entry(name).or_insert([category, description]);
            }
        }
        if book.rows.len() != self.book.rows.len() {
            self.save(book);
        }
    }
}
pub fn connect(dir: Option<&Path>, addr: Option<SocketAddr>, profile: u32) {
    let path = dir
        .zip(addr)
        .map(|(d, a)| preferences::endpoint(d, a).with_file_name("commands.json"));
    let mut st = STATE.lock().unwrap();
    *st = State::open(path, profile, st.epoch.wrapping_add(1));
}
pub fn request(keys: &[String]) -> Option<u64> {
    if !keys.iter().any(|k| k.contains('/')) {
        return None;
    }
    STATE.lock().unwrap().claim(keys, Instant::now())
}
pub fn record(epoch: u64, keys: &[String], entries: Vec<[String; 3]>) {
    STATE.lock().unwrap().add(epoch, keys, entries);
}

type Visit = extern "C" fn(*const c_char, *const c_char, *const c_char, u32);
#[unsafe(no_mangle)]
extern "C" fn dictionary_count(profile: u32) -> u32 {
    let st = STATE.lock().unwrap();
    if profile == st.profile {
        st.book.rows.len() as u32
    } else {
        0
    }
}
fn visit(cb: Visit, key: &str, pair: &[String; 2], icon: u8) {
    if let (Ok(k), Ok(c), Ok(d)) = (
        CString::new(key),
        CString::new(pair[0].as_str()),
        CString::new(pair[1].as_str()),
    ) {
        cb(k.as_ptr(), c.as_ptr(), d.as_ptr(), icon.into());
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn dictionary_read(
    profile: u32,
    revision: *mut u32,
    search: *const c_char,
    cb: Visit,
) -> u32 {
    let st = STATE.lock().unwrap();
    if profile != st.profile {
        return 0;
    }
    if unsafe { *revision } != st.revision {
        let query = unsafe { CStr::from_ptr(search) }
            .to_string_lossy()
            .to_lowercase();
        cb(std::ptr::null(), std::ptr::null(), std::ptr::null(), 0);
        let book = st.review.as_ref().map_or(&st.book, |r| &r.translated);
        for (k, v) in &book.rows {
            if query.is_empty()
                || [k, &v[0], &v[1]]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&query))
            {
                visit(cb, k, v, book.icons.get(&v[0]).copied().unwrap_or_default());
            }
        }
        unsafe { *revision = st.revision };
    }
    u32::from(st.path.is_some())
        | u32::from(st.book.enabled) << 1
        | u32::from(st.error) << 2
        | u32::from(st.translating) << 3
        | u32::from(st.review.is_some()) << 4
        | (st.book.engine as u32) << 8
        | u32::from(st.progress) << 16
}
#[unsafe(no_mangle)]
unsafe extern "C" fn dictionary_change(
    profile: u32,
    action: u32,
    name: *const c_char,
    cat: *const c_char,
    desc: *const c_char,
    mode: usize,
    engine: usize,
    icon: u32,
) -> bool {
    let mut st = STATE.lock().unwrap();
    if st.profile != profile || st.path.is_none() {
        return false;
    }
    if action == 3 || action == 4 {
        st.cancel_translation();
        if action == 4 {
            return true;
        }
        if engine >= 49 || !(1..MODES.len()).contains(&mode) || st.book.rows.is_empty() {
            return false;
        }
        st.pending = Some((mode, engine));
        st.translating = true;
        return true;
    }
    if action == 6 {
        return st.apply_translation();
    }
    let [key, c, d] = [name, cat, desc].map(|p| {
        unsafe { CStr::from_ptr(p) }
            .to_string_lossy()
            .trim()
            .to_owned()
    });
    let mut book = st.book.clone();
    match action {
        5 if engine < 49 => {
            book.engine = engine;
            st.claimed.clear();
            st.epoch += 1;
        }
        0 => {
            book.enabled = !book.enabled;
            st.claimed.clear();
            st.epoch += 1;
        }
        1 if command(&key) && clean(&c, 96) && clean(&d, 256) => {
            book.hidden.remove(&key);
            // The chosen icon belongs to the category, including future entries.
            if (1..=8).contains(&icon) {
                book.icons.insert(c.clone(), icon as u8);
            } else {
                book.icons.remove(&c);
            }
            book.rows.insert(key, [c, d]);
        }
        2 if book.rows.remove(&key).is_some() => {
            book.hidden.insert(key);
        }
        _ => return false,
    }
    st.save(book)
}

#[derive(Default)]
pub struct Listener {
    scope: (u64, usize, usize),
    pending: std::collections::VecDeque<(Instant, String)>,
    worker: Option<Service>,
    used: Option<Instant>,
}
impl Listener {
    pub fn tick(
        &mut self,
        root: &Path,
        mode: usize,
        rows: &[crate::client::Row],
        previous: &[crate::client::Row],
        page: Page,
        translating: bool,
    ) {
        let st = STATE.lock().unwrap();
        if !st.book.enabled {
            drop(st);
            if self.scope.0 != 0 {
                *self = Self::default();
            }
            return;
        }
        let epoch = st.epoch;
        let fallback = st.book.engine;
        drop(st);
        // Mode zero has no translation worker but the default menu pair is route one.
        let mode = mode.max(1);
        let model = crate::online::chat_model();
        let shared = model.filter(|_| translating);
        let engine = shared.unwrap_or_else(|| {
            if fallback != 0 {
                fallback
            } else {
                model.unwrap_or(0)
            }
        });
        let scope = (epoch, mode, engine);
        if scope != self.scope {
            *self = Self {
                scope,
                ..Default::default()
            };
        }
        if engine == 0 || engine >= 49 {
            return;
        }
        let now = Instant::now();
        if rows != previous {
            let from = crate::client::retained(previous, rows);
            for row in &rows[from..] {
                if !row.body.contains(&b'/') {
                    continue;
                }
                let Ok(doc) = Document::new(&row.body, page, &[]) else {
                    continue;
                };
                if !doc.spans().any(|(kind, _)| kind == Kind::Command) {
                    continue;
                }
                let text: String = doc
                    .spans()
                    .filter(|(k, _)| !matches!(k, Kind::Color(_) | Kind::Control))
                    .map(|(_, s)| s)
                    .collect();
                if self.pending.len() >= 128 {
                    self.pending.pop_front();
                }
                self.pending.push_back((
                    now + Duration::from_millis(if shared.is_some() { 1200 } else { 120 }),
                    text,
                ));
            }
        }
        if let Some(worker) = &mut self.worker {
            if !worker.poll()
                || self
                    .used
                    .is_some_and(|t| t.elapsed() > Duration::from_secs(60))
            {
                self.worker = None;
            }
        }
        while let Some((deadline, text)) = self.pending.front() {
            if now < *deadline {
                break;
            }
            let st = STATE.lock().unwrap();
            let missing = st.epoch == epoch
                && names(std::slice::from_ref(text))
                    .iter()
                    .any(|k| st.needed(k, now));
            drop(st);
            if !missing {
                self.pending.pop_front();
                continue;
            }
            let pair = MODES[mode].0;
            if self.worker.is_none() {
                let Some(route) = crate::online::dictionary_route(engine, pair)
                    .filter(|r| matches!(r.profile.id, 2..=10))
                else {
                    self.pending.clear();
                    return;
                };
                self.worker = Service::network(root.into(), pair, route).map(|mut worker| {
                    worker.remote = Some(engine);
                    worker
                });
                self.used = Some(now);
            }
            let Some(worker) = &mut self.worker else {
                self.pending.clear();
                return;
            };
            if !worker.ready {
                break;
            }
            // A previous dictionary-only response may have omitted this entry.
            // Recreate that private worker after its queue drains so its translation
            // cache cannot suppress a later attempt.
            if worker.cache.contains_key(text) {
                if worker.busy() {
                    break;
                }
                self.worker = None;
                break;
            }
            worker.selected = 512;
            worker.request(text);
            self.used = Some(now);
            self.pending.pop_front();
        }
    }
}

// Swap the in-memory snapshot only for the hidden DX9 fixture. These command
// names and icons never seed a player's dictionary or reach a service.
pub(crate) fn preview(root: &Path, check: i32, render: impl FnOnce() -> i32) -> i32 {
    let mut sample = State {
        profile: 0,
        path: Some(root.join("fixture-commands.json")),
        revision: 1,
        ..Default::default()
    };
    let en = check == 60;
    sample.book.enabled = check != 66;
    if check != 66 {
        for (i, ru, english, commands) in [
            (
                1,
                "Деньги",
                "Money",
                [
                    ("/pay", "передать деньги", "Give money"),
                    ("/saldo", "проверить баланс", "Check balance"),
                ],
            ),
            (
                2,
                "Связь",
                "Phone",
                [
                    ("/llamar", "позвонить игроку", "Call a player"),
                    ("/sms", "отправить сообщение", "Send a message"),
                ],
            ),
            (
                3,
                "Транспорт",
                "Vehicles",
                [
                    ("/llenar", "заправить машину", "Refuel the car"),
                    ("/motor", "завести двигатель", "Start the engine"),
                ],
            ),
            (
                6,
                "Работа",
                "Work",
                [
                    ("/empleo", "найти работу", "Find a job"),
                    ("/sueldo", "получить зарплату", "Collect pay"),
                ],
            ),
        ] {
            let category = if en { english } else { ru };
            sample.book.icons.insert(category.into(), i);
            for (name, description, english) in commands {
                sample.book.rows.insert(
                    name.into(),
                    [
                        category.into(),
                        (if en { english } else { description }).into(),
                    ],
                );
            }
        }
    }
    let old = std::mem::replace(&mut *STATE.lock().unwrap(), sample);
    let result = render();
    *STATE.lock().unwrap() = old;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_command_claims_expire_after_an_unanswered_request() {
        let mut state = State::default();
        state.book.enabled = true;
        let now = Instant::now();
        let keys = ["/pay 12".to_string()];
        assert_eq!(state.claim(&keys, now), Some(0));
        assert_eq!(state.claim(&["Other: /pay".into()], now), None);
        assert_eq!(state.claim(&["/pay /motor".into()], now), Some(0));
        assert_eq!(state.claim(&keys, now + Duration::from_secs(91)), Some(0));
        assert!(!command("/pay 15"));
        assert!(command("/cmd(arg)"));
    }
    #[test]
    fn server_book_keeps_manual_edits_and_rejects_foreign_commands() {
        let root =
            PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap_or_else(|| "target".into()))
                .join(format!(
                    "book-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                ));
        let path = |port| {
            preferences::endpoint(&root, SocketAddr::from(([127, 0, 0, 1], port)))
                .with_file_name("commands.json")
        };
        let mut st = State::open(Some(path(7777)), 1, 1);
        let keys = ["[Vehicles] /llenar /motor".into(), "/pay 15".into()];
        let entries = || {
            vec![
                ["/llenar", "Transport", "Refuel"].map(String::from),
                ["/motor", "Transport", "Start engine"].map(String::from),
                ["/pay", "Money", "Give money"].map(String::from),
                ["/fake", "Money", "Missing"].map(String::from),
            ]
        };
        st.add(1, &keys, entries());
        assert!(st.book.rows.is_empty());
        st.book.enabled = true;
        st.add(2, &keys, entries());
        assert!(st.book.rows.is_empty());
        st.add(1, &keys, entries());
        assert_eq!(st.book.rows.len(), 3);
        let mut book = st.book.clone();
        book.rows.get_mut("/pay").unwrap()[1] = "My edit".into();
        book.rows.remove("/motor");
        book.hidden.insert("/motor".into());
        book.icons.insert("Money".into(), 1);
        book.icons.insert("Unused".into(), 3);
        assert!(st.save(book));
        let mut loaded = State::open(Some(path(7777)), 2, 3);
        loaded.add(3, &keys, entries());
        assert_eq!(loaded.book.rows["/pay"][1], "My edit");
        assert_eq!(loaded.book.icons, BTreeMap::from([("Money".into(), 1)]));
        assert!(!loaded.book.rows.contains_key("/motor"));
        assert!(State::open(Some(path(7778)), 3, 4).book.rows.is_empty());
    }
}
