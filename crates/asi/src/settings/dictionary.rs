//! Per-endpoint command notes. Model output never becomes a game action.
use crate::{preferences, service::Service, view::MODES};
use samp_text::{Document, Kind, Page, command_variants};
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
#[path = "dictionary/sources.rs"]
mod sources;
pub(crate) use sources::{listening, observe};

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
    // Older books stored one shared description for a compact command.
    // Only these inherited descriptions may be refined on first observation.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    inherited: BTreeSet<String>,
}

impl Book {
    fn categories(&self) -> Vec<String> {
        self.rows.values().map(|[name, _]| name)
            .collect::<BTreeSet<_>>().into_iter().cloned().collect()
    }

    fn known(&self, name: &str) -> bool {
        self.hidden.contains(name) || self.rows.contains_key(name) && !self.inherited.contains(name)
    }

    fn expand_legacy(&mut self) {
        let groups: Vec<_> = self.hidden.iter().chain(self.rows.keys())
            .filter(|s| s.contains('(')).cloned().collect();
        for token in groups {
            let variants = command_variants(&token);
            if variants.is_empty() || self.rows.len() + self.hidden.len() + variants.len() > 2049 {
                continue;
            }
            let entry = self.rows.remove(&token);
            let hidden = self.hidden.remove(&token);
            for name in variants {
                if self.rows.contains_key(&name) || self.hidden.contains(&name) {
                    continue;
                }
                if hidden {
                    self.hidden.insert(name);
                } else if let Some(pair) = &entry {
                    self.inherited.insert(name.clone());
                    self.rows.insert(name, pair.clone());
                }
            }
        }
        self.inherited.retain(|name| self.rows.contains_key(name));
    }

    fn set_icon(&mut self, category: &str, icon: u32) {
        if (1..=8).contains(&icon) {
            self.icons.insert(category.to_owned(), icon as u8);
        } else {
            self.icons.remove(category);
        }
    }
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
    claimed: BTreeMap<String, Observation>,
    sources: sources::Sources,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

#[derive(Clone, Debug)]
pub(crate) struct Claim {
    epoch: u64,
    pub names: Vec<String>,
    pub siblings: Vec<String>,
}

impl Claim {
    pub fn categories(&self) -> Vec<String> {
        let st = STATE.lock().unwrap();
        if self.epoch == st.epoch && st.book.enabled {
            st.book.categories()
        } else {
            vec![]
        }
    }

    pub fn pending(&self) -> Option<Self> {
        let st = STATE.lock().unwrap();
        if self.epoch != st.epoch || !st.book.enabled {
            return None;
        }
        let mut next = self.clone();
        next.names.retain(|name| !st.book.known(name));
        (!next.names.is_empty()).then_some(next)
    }

    pub fn release(&self) {
        let mut st = STATE.lock().unwrap();
        if st.epoch == self.epoch {
            for name in &self.names {
                st.claimed.remove(name);
            }
        }
    }
}
fn clean(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}

// Only automatically created category titles follow this display convention.
// Manual names, descriptions, acronyms and the rest of the title keep their case.
fn new_category_title(name: &str) -> String {
    let mut title = name.trim().to_owned();
    if let Some((i, first)) = title.char_indices().find(|(_, c)| c.is_alphabetic())
        && first.is_lowercase()
    {
        title.replace_range(i..i + first.len_utf8(), &first.to_uppercase().to_string());
    }
    title
}

fn command(s: &str) -> bool {
    clean(s, 64)
        && Document::new(s.as_bytes(), Page::Utf8, &[])
            .is_ok_and(|doc| doc.spans().eq([(Kind::Command, s)]))
}

// A declined mention should suppress redraws of that source, without
// preventing a later help line from supplying new context. Limit extra
// evaluations on rapidly changing text within the normal cooldown.
type RowId = [u8; 32];
const MAX_CONTEXTS: usize = 4;
struct Observation {
    until: Instant,
    declined: bool,
    rows: BTreeSet<RowId>,
}

fn occurrences(keys: &[String]) -> BTreeMap<String, BTreeSet<RowId>> {
    use sha2::{Digest, Sha256};
    let mut result = BTreeMap::<String, BTreeSet<RowId>>::new();
    for key in keys.iter().filter(|s| s.contains('/')) {
        let text = crate::online::visible_key(key);
        let id = RowId::from(Sha256::digest(text.trim().as_bytes()));
        for token in Document::commands_in(&text).filter(|s| clean(s, 64)) {
            for name in command_variants(token) {
                let rows = result.entry(name).or_default();
                if rows.len() < MAX_CONTEXTS {
                    rows.insert(id);
                }
            }
        }
    }
    result
}

impl State {
    fn needed(&self, name: &str, rows: &BTreeSet<RowId>, now: Instant) -> bool {
        self.book.enabled
            && (self.book.inherited.contains(name) || self.book.rows.len() + self.book.hidden.len() < 2048)
            && !self.book.known(name)
            && self.claimed.get(name).is_none_or(|old| {
                old.until <= now || (old.declined && old.rows.len() < MAX_CONTEXTS
                    && !rows.is_subset(&old.rows))
            })
    }

    fn has_candidates(&self, keys: &[String], now: Instant) -> bool {
        occurrences(keys).iter().any(|(name, rows)| self.needed(name, rows, now))
    }

    // Both the translation queue and collection-only requests use this snapshot.
    fn claim(&mut self, keys: &[String], now: Instant) -> Option<Claim> {
        if !self.book.enabled {
            return None;
        }
        self.claimed.retain(|_, old| old.until > now);
        let mut requested = Vec::new();
        for (name, rows) in occurrences(keys) {
            if self.claimed.len() >= 2048 && !self.claimed.contains_key(&name) {
                continue;
            }
            if self.needed(&name, &rows, now) {
                let old = self.claimed.entry(name.clone()).or_insert_with(|| Observation {
                    until: now + Duration::from_secs(90),
                    declined: false,
                    rows: BTreeSet::new(),
                });
                old.declined = false;
                for id in rows {
                    if old.rows.len() == MAX_CONTEXTS { break; }
                    old.rows.insert(id);
                }
                requested.push(name);
            }
        }
        (!requested.is_empty()).then_some(Claim {
            epoch: self.epoch,
            names: requested,
            siblings: Vec::new(),
        })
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
                st.book.expand_legacy();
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
        book.inherited.retain(|name| book.rows.contains_key(name));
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

    fn rename_category(&mut self, old: &str, new: &str, icon: u32) -> bool {
        if !clean(new, 96) || !self.book.rows.values().any(|v| v[0] == old)
            || old != new && self.book.rows.values().any(|v| v[0] == new)
        {
            return false;
        }
        // Always edit the complete server book, including rows hidden by search.
        let mut book = self.book.clone();
        for [category, _] in book.rows.values_mut() {
            if category == old {
                *category = new.to_owned();
            }
        }
        book.set_icon(new, icon);
        self.save(book)
    }
    fn reset_entries(&mut self, clear_all: bool) -> bool {
        let mut book = self.book.clone();
        book.hidden.clear();
        if clear_all {
            book.rows.clear();
            book.icons.clear();
        }
        if !self.save(book) {
            return false;
        }
        self.claimed.clear();
        self.epoch = self.epoch.wrapping_add(1);
        self.cancel_translation();
        true
    }

    fn add(&mut self, claim: &mut Claim, entries: Vec<[String; 3]>) -> usize {
        if self.epoch != claim.epoch || !self.book.enabled {
            claim.names.clear();
            return 0;
        }
        let mut book = self.book.clone();
        let mut answered = BTreeSet::new();
        let mut refined = false;
        // Resolve an unambiguous case-insensitive match to the player's spelling.
        // Distinct manually named categories must never merge.
        let mut categories = BTreeMap::new();
        for name in book.categories() {
            categories.entry(name.to_lowercase()).and_modify(|v| *v = None).or_insert(Some(name));
        }
        for [name, category, description] in entries {
            if claim.names.binary_search(&name).is_err() { continue; }
            let description = description.trim().to_lowercase();
            if book.rows.len() + book.hidden.len() >= 2048 && !book.inherited.contains(&name) {
                answered.insert(name);
                continue;
            }
            if category.is_empty() && description.is_empty() {
                // An explicit abstention completes this source without a retry.
                if let Some(old) = self.claimed.get_mut(&name) {
                    old.declined = true;
                }
                answered.insert(name);
            } else if !book.hidden.contains(&name)
                && clean(&category, 96)
                && clean(&description, 256)
            {
                if book.inherited.remove(&name) {
                    book.rows.get_mut(&name).unwrap()[1] = description;
                    refined = true;
                } else {
                    let category = categories.entry(category.trim().to_lowercase())
                        .or_insert_with(|| Some(new_category_title(&category))).clone().unwrap_or(category);
                    if !clean(&category, 96) { continue; }
                    book.rows.entry(name).or_insert([category, description]);
                }
            }
        }
        let added = book.rows.len() - self.book.rows.len();
        if (added > 0 || refined) && !self.save(book) {
            claim.names.clear();
            return 0;
        }
        claim.names.retain(|name| {
            !answered.contains(name) && !self.book.known(name)
        });
        added
    }
}
pub fn connect(dir: Option<&Path>, addr: Option<SocketAddr>, profile: u32) {
    sources::configure(None);
    let path = dir
        .zip(addr)
        .map(|(d, a)| preferences::endpoint(d, a).with_file_name("commands.json"));
    let mut st = STATE.lock().unwrap();
    *st = State::open(path, profile, st.epoch.wrapping_add(1));
}
pub fn request(keys: &[String], observed: Option<&(u64, Vec<String>)>) -> Option<Claim> {
    if !keys.iter().any(|k| k.contains('/'))
        && !observed.is_some_and(|(_, rows)| rows.iter().any(|k| k.contains('/')))
    {
        return None;
    }
    let mut st = STATE.lock().unwrap();
    let Some((epoch, rows)) = observed else {
        return st.claim(keys, Instant::now());
    };
    if *epoch != st.epoch || !st.book.enabled {
        return None;
    }
    // Cached translations and untranslatable headings are still part of the
    // current help list. Preserve them as references, never as new display jobs.
    let mut seen: BTreeSet<_> = keys.iter().map(|s| crate::online::visible_key(s)).collect();
    let mut bytes = keys.iter().map(String::len).sum::<usize>();
    let mut input = keys.to_vec();
    for row in rows {
        if seen.insert(std::borrow::Cow::Borrowed(row)) {
            bytes += row.len();
            if bytes > crate::contract::LLM_INPUT_BYTES {
                break;
            }
            input.push(row.clone());
        }
    }
    let mut claim = st.claim(&input, Instant::now())?;
    claim.siblings = input.split_off(keys.len());
    Some(claim)
}
pub fn record(claim: &mut Claim, entries: Vec<[String; 3]>) -> usize {
    STATE.lock().unwrap().add(claim, entries)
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
        | u32::from(!st.book.hidden.is_empty()) << 5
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
    if matches!(action, 7 | 8) {
        return st.reset_entries(action == 7);
    }
    let [key, c, d] = [name, cat, desc].map(|p| {
        unsafe { CStr::from_ptr(p) }
            .to_string_lossy()
            .trim()
            .to_owned()
    });
    if action == 9 {
        return st.rename_category(&key, &c, icon);
    }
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
        1 if command(&key) && !key.contains('(') && clean(&c, 96) && clean(&d, 256) => {
            book.hidden.remove(&key);
            book.inherited.remove(&key);
            // The chosen icon belongs to the category, including future entries.
            book.set_icon(&c, icon);
            book.rows.insert(key, [c, d]);
        }
        10 if book.rows.contains_key(&key) => {
            // Legacy books have no author information. Only the player can
            // nominate an existing description for replacement.
            book.inherited.insert(key.clone());
            st.claimed.remove(&key);
            st.epoch = st.epoch.wrapping_add(1);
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
    pending: std::collections::VecDeque<String>,
    surfaces: std::collections::VecDeque<(u16, String)>,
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
        chat: Option<&mut Service>,
    ) {
        let mut st = STATE.lock().unwrap();
        sources::configure(st.book.enabled.then_some(page));
        if !st.book.enabled {
            st.sources = sources::Sources::default();
            drop(st);
            if self.scope.0 != 0 {
                *self = Self::default();
            }
            return;
        }
        let epoch = st.epoch;
        let fallback = st.book.engine;
        let incoming = st.sources.take(epoch, Instant::now());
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
        for source in incoming {
            let Some(text) = source.text() else { continue };
            let st = STATE.lock().unwrap();
            if st.epoch != epoch || !st.has_candidates(std::slice::from_ref(&text), now) {
                continue;
            }
            if self.surfaces.len() >= crate::client::KEEP { self.surfaces.pop_front(); }
            self.surfaces.push_back((source.surface, text));
        }
        if rows != previous {
            let from = crate::client::retained(previous, rows);
            for row in &rows[from..] {
                // Keep the title and all siblings. The shared queue decides
                // whether the complete window contains any new commands.
                let Some(text) = crate::online::chat_body(row, page) else {
                    continue;
                };
                if self.pending.len() >= crate::client::KEEP {
                    self.pending.pop_front();
                }
                self.pending.push_back(text);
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
        if self.pending.is_empty() && self.surfaces.is_empty() {
            return;
        }
        if !self.pending.is_empty() && shared.is_some() {
            if chat.is_some_and(|s| s.collecting_chat(epoch, self.pending.make_contiguous())) {
                return;
            }
            // In the normal case every new name was claimed by chat. Only
            // bypassed or previously cached translations need a separate job.
            let st = STATE.lock().unwrap();
            let missing = st.epoch == epoch
                && st.has_candidates(self.pending.make_contiguous(), now);
            if !missing {
                self.pending.clear();
                if self.surfaces.is_empty() { return; }
            }
        }
        if self.worker.is_none() {
            let pair = MODES[mode].0;
            self.worker = crate::online::dictionary_route(engine, pair)
                .filter(|r| matches!(r.profile.id, 2..=10))
                .and_then(|route| Service::network(root.into(), pair, route))
                .map(|mut worker| {
                    worker.remote = Some(engine);
                    worker.selected = 512;
                    worker
                });
            self.used = Some(now);
        }
        let Some(worker) = &mut self.worker else {
            self.pending.clear();
            self.surfaces.clear();
            return;
        };
        if worker.ready && !worker.busy() {
            // Keep unrelated UI and chat out of each other's collection window.
            if self.pending.is_empty() && let Some(&(surface, _)) = self.surfaces.front() {
                while let Some((_, text)) = self.surfaces.pop_front_if(|(kind, _)| *kind == surface) {
                    worker.request(&text);
                }
            }
            for text in self.pending.drain(..) {
                worker.request(&text);
            }
            self.used = Some(now);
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
    let en = matches!(check, 60 | 73);
    sample.book.enabled = check != 66;
    if check == 70 {
        sample.book.hidden.insert("/old".into());
    }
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
    fn new_category_titles_capitalize_only_the_first_letter() {
        assert_eq!(new_category_title("транспорт и RP"), "Транспорт и RP");
        assert_eq!(new_category_title("  3D labels "), "3D labels");
        assert_eq!(new_category_title("équipe VIP"), "Équipe VIP");
        assert_eq!(new_category_title("«дії»"), "«Дії»");
        assert_eq!(new_category_title("交通工具"), "交通工具");
    }
    #[test]
    fn repeated_command_claims_expire_after_an_unanswered_request() {
        let mut state = State::default();
        state.book.enabled = true;
        let now = Instant::now();
        let keys = ["/pay 12".to_string()];
        assert_eq!(state.claim(&keys, now).unwrap().names, ["/pay"]);
        assert!(state.claim(&["Other: /pay".into()], now).is_none());
        assert_eq!(
            state.claim(&["/pay /motor".into()], now).unwrap().names,
            ["/motor"]
        );
        assert_eq!(
            state
                .claim(&keys, now + Duration::from_secs(91))
                .unwrap()
                .names,
            ["/pay"]
        );
        assert!(!command("/pay 15"));
        assert!(command("/cmd(arg)"));
    }
    #[test]
    fn dictionary_decisions_follow_context_including_quoted_names() {
        let mut st = State::default();
        st.book.enabled = true;
        let now = Instant::now();
        let rows = ["\x1eComando desconocido (\x1f/bloqueda\x1f) utiliza /ayuda o /duda.".to_owned()];
        let mut claim = st.claim(&rows, now).unwrap();
        assert_eq!(claim.names, ["/ayuda", "/bloqueda", "/duda"]);
        assert!(st.claim(&["Usa (/bloqueda) para continuar".into()], now).is_none());
        assert_eq!(st.add(&mut claim, vec![
            ["/bloqueda", "", ""].map(String::from),
        ]), 0);
        assert_eq!(claim.names, ["/ayuda", "/duda"]);
        assert!(!st.book.rows.contains_key("/bloqueda"));
        assert!(!st.has_candidates(&rows, now));
        assert!(st.claim(&["Comando desconocido (/bloqueda) utiliza /ayuda o /duda.".into()], now).is_none());
        let next = ["Usa (/bloqueda) para continuar".into(), "Try \"/confirm\".".into()];
        assert!(st.has_candidates(&next, now));
        let mut second = st.claim(&next, now).unwrap();
        assert_eq!(second.names, ["/bloqueda", "/confirm"]);
        st.add(&mut second, vec![["/bloqueda", "", ""], ["/confirm", "", ""]]
            .into_iter().map(|row| row.map(String::from)).collect());
        assert!(second.names.is_empty());
        assert!(st.claim(&next, now).is_none());
        assert!(st.claim(&rows, now).is_none());
    }

    #[test]
    fn changing_mentions_cannot_bypass_the_collection_budget() {
        let mut st = State::default();
        st.book.enabled = true;
        let now = Instant::now();
        for i in 0..MAX_CONTEXTS {
            let mut claim = st.claim(&[format!("Mention {i}: /test")], now).unwrap();
            st.add(&mut claim, vec![["/test", "", ""].map(String::from)]);
        }
        let more = ["More: /test".into()];
        assert!(st.claim(&more, now).is_none());
        assert!(st.claim(&more, now + Duration::from_secs(91)).is_some());
    }

    #[test]
    fn collection_distinguishes_compact_commands_from_slashes_in_headings() {
        let keys = ["\x1e[Cars/Bikes]\x1f /lights /(open)(close)door /horn".to_owned()];
        assert_eq!(
            occurrences(&keys).into_keys().collect::<BTreeSet<_>>(),
            BTreeSet::from(["/lights", "/opendoor", "/closedoor", "/horn"].map(String::from))
        );
        let mut st = State::default();
        st.book.enabled = true;
        st.path = Some(PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap_or_else(|| "target".into()))
            .join(format!("normalized-{}",std::process::id())).join("commands.json"));
        let mut claim = st.claim(&keys, Instant::now()).unwrap();
        st.add(
            &mut claim,
            vec![
                ["/lights", "", ""].map(String::from),
                ["/horn", "Cars", "  Включить Сигнал у машины рядом с домом  "].map(String::from),
            ],
        );
        assert_eq!(claim.names, ["/closedoor", "/opendoor"]);
        assert_eq!(st.book.rows["/horn"][1], "включить сигнал у машины рядом с домом");
        assert_eq!(command_variants("/(q)letrero"), ["/qletrero", "/letrero"]);
        assert_eq!(command_variants("/(panel)ventanilla"), ["/panelventanilla", "/ventanilla"]);
        assert_eq!(command_variants("/cmd(opt)"), ["/cmdopt", "/cmd"]);
        assert_eq!(command_variants("(/pre)cmd"), ["/precmd", "/cmd"]);
        assert_eq!(command_variants("/a(b)(c)d"), ["/abd", "/acd"]);
        assert!(command_variants("/pay 20").is_empty());
        assert!(command_variants("/(foo)(bar").is_empty());
    }

    #[test]
    fn legacy_groups_split_once_and_only_inherited_descriptions_can_change() {
        let path = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap_or_else(|| "target".into()))
            .join(format!("legacy-commands-{}", std::process::id())).join("commands.json");
        let mut book = Book { enabled: true, ..Default::default() };
        let token = "/(encender)(apagar)neon";
        book.rows.insert(token.into(), ["Vehicles", "Toggle"].map(str::to_owned));
        book.rows.insert("/encenderneon".into(), ["Vehicles", "My edit"].map(str::to_owned));
        book.rows.insert("/duda".into(), ["help", "Ask"].map(str::to_owned));
        book.icons.insert("Vehicles".into(), 2);
        book.hidden.insert("/(x)door".into());
        preferences::save(&path, &serde_json::to_string(&book).unwrap()).unwrap();
        let mut state = State::open(Some(path.clone()), 1, 1);
        assert!(!state.book.rows.contains_key(token));
        assert_eq!(state.book.rows.len(), 3);
        assert_eq!(state.book.rows["/apagarneon"][1], "Toggle");
        assert_eq!(state.book.hidden, BTreeSet::from(["/door", "/xdoor"].map(str::to_owned)));
        assert!(!state.rename_category("Vehicles", "help", 4));
        assert!(!state.rename_category("Vehicles", " ", 4));
        assert!(!state.rename_category("Unknown", "New", 4));
        assert!(state.rename_category("Vehicles", "Транспорт", 4));
        let mut state = State::open(Some(path.clone()), 1, 2);
        assert_eq!(state.book.icons, BTreeMap::from([("Транспорт".into(), 4)]));
        assert_eq!(state.book.categories(), ["help", "Транспорт"]);
        let keys = [format!("Help: {token} /wrong /duda /ayuda /job")];
        let mut claim = state.claim(&keys, Instant::now()).unwrap();
        assert_eq!(claim.names, ["/apagarneon", "/ayuda", "/job", "/wrong"]);
        state.add(&mut claim, vec![
            ["/encenderneon", "Cars", "On"].map(str::to_owned),
            ["/apagarneon", "Cars", "Turn neon off"].map(str::to_owned),
            ["/wrong", "", ""].map(str::to_owned),
            ["/ayuda", "Help", "Help"].map(str::to_owned),
            ["/job", "работа", "Найти работу"].map(str::to_owned),
        ]);
        assert!(claim.names.is_empty());
        let saved = State::open(Some(path), 1, 3);
        assert_eq!(saved.book.rows["/encenderneon"], ["Транспорт", "My edit"]);
        assert_eq!(saved.book.rows["/apagarneon"], ["Транспорт", "turn neon off"]);
        assert_eq!(saved.book.rows["/duda"], ["help", "Ask"]);
        assert_eq!(saved.book.rows["/ayuda"], ["help", "help"]);
        assert_eq!(saved.book.rows["/job"], ["Работа", "найти работу"]);
        assert!(!saved.book.rows.contains_key("/wrong"));
        assert!(saved.book.inherited.is_empty());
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
        let claim = |epoch| Claim {
            epoch,
            names: occurrences(&keys).into_keys().collect(),
            siblings: Vec::new(),
        };
        st.add(&mut claim(1), entries());
        assert!(st.book.rows.is_empty());
        st.book.enabled = true;
        st.add(&mut claim(2), entries());
        assert!(st.book.rows.is_empty());
        st.add(&mut claim(1), entries());
        assert_eq!(st.book.rows.len(), 3);
        let mut book = st.book.clone();
        book.rows.get_mut("/pay").unwrap()[1] = "My edit".into();
        book.rows.remove("/motor");
        book.hidden.insert("/motor".into());
        book.icons.insert("Money".into(), 1);
        book.icons.insert("Unused".into(), 3);
        assert!(st.save(book));
        let mut loaded = State::open(Some(path(7777)), 2, 3);
        loaded.add(&mut claim(3), entries());
        assert_eq!(loaded.book.rows["/pay"][1], "My edit");
        assert_eq!(loaded.book.icons, BTreeMap::from([("Money".into(), 1)]));
        assert!(!loaded.book.rows.contains_key("/motor"));
        assert!(State::open(Some(path(7778)), 3, 4).book.rows.is_empty());
        loaded.book.engine = 2;
        assert!(loaded.reset_entries(false));
        assert!(loaded.book.hidden.is_empty());
        assert_eq!(loaded.book.rows.len(), 2);
        let mut stale = loaded.claim(&keys, Instant::now()).unwrap();
        assert!(loaded.reset_entries(true));
        assert_eq!(loaded.add(&mut stale, entries()), 0);
        let mut fresh = State::open(Some(path(7777)), 4, 5);
        assert!(fresh.book.enabled && fresh.book.engine == 2);
        assert!(
            fresh.book.rows.is_empty()
                && fresh.book.icons.is_empty()
                && fresh.book.hidden.is_empty()
        );
        assert_eq!(fresh.claim(&keys, Instant::now()).unwrap().names.len(), 3);
    }
}
