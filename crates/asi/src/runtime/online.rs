#[cfg(test)]
#[path = "online_tests.rs"]
mod tests;
use crate::{contract::*, preferences, service::Service};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU32, Ordering::*},
    },
    time::Instant,
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

const OBJECT_TEXT: usize = 8;
const PATH_COUNT: usize = OBJECT_TEXT + 1;
const OUTGOING: u16 = (1 << 6) | (1 << 7);
const INCOMING: u16 = ((1 << PATH_COUNT) - 1) & !OUTGOING;

fn outgoing(index: usize) -> bool {
    matches!(index, 6 | 7)
}

#[derive(Clone, Serialize, Deserialize)]
struct ObjectRoute {
    provider: usize,
    local_backup: bool,
}
impl Default for ObjectRoute {
    fn default() -> Self {
        Self { provider: usize::MAX, local_backup: true }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    version: u32,
    input: usize,
    output: usize,
    backup: usize,
    profiles: Vec<Profile>,
    #[serde(default)]
    saved: Vec<usize>,
    #[serde(default = "inherit_paths")]
    paths: [usize; 8],
    #[serde(default = "default_backup")]
    local_backup: [bool; 8],
    // Keep both fixed-size arrays readable by older installations on rollback.
    #[serde(default)]
    object_text: ObjectRoute,
}
fn default_backup() -> [bool; 8] {
    [true; 8]
}
fn inherit_paths() -> [usize; 8] {
    [usize::MAX; 8]
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            saved: vec![],
            paths: inherit_paths(),
            local_backup: default_backup(),
            object_text: ObjectRoute::default(),
            version: 1,
            input: 0,
            output: 0,
            backup: 0,
            profiles: (0..BASE.len()).map(Profile::preset).collect(),
        }
    }
}
#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub struct Changes(pub u16);
impl Changes {
    pub fn incoming(self) -> bool { self.0 & INCOMING != 0 }
    pub fn outgoing(self) -> bool { self.0 & OUTGOING != 0 }
}

impl Settings {
    // Compare the routes prepare_path actually uses. An explicit selection
    // overrides the default, and local paths have no secondary fallback.
    fn changes(&self, next: &Self) -> Changes {
        let mut mask = 0;
        for i in 0..PATH_COUNT {
            let id = self.selected(i);
            // A fallback is consulted on failure. It never invalidates a successful answer.
            if id != next.selected(i)
                || (id != 0 && self.profiles[id] != next.profiles[id])
            {
                mask |= 1 << i;
            }
        }
        Changes(mask)
    }

    fn path(&self, index: usize) -> (usize, bool) {
        if index == OBJECT_TEXT {
            (self.object_text.provider, self.object_text.local_backup)
        } else {
            (self.paths[index], self.local_backup[index])
        }
    }

    fn selected(&self, index: usize) -> usize {
        match self.path(index).0 {
            usize::MAX if outgoing(index) => self.output,
            usize::MAX => self.input,
            id => id,
        }
    }

    fn valid(&self) -> bool {
        self.version == 1
            && self.input < self.profiles.len()
            && self.input != 15
            && self.output < self.profiles.len()
            && self.output != 15
            && self.backup < self.profiles.len()
            && (17..=49).contains(&self.profiles.len())
            && self
                .profiles
                .iter()
                .enumerate()
                .skip(1)
                .all(|(i, p)| (i >= 17 || p.id == i) && p.valid())
            && self
                .saved
                .iter()
                .all(|i| *i > 0 && *i != 15 && *i < self.profiles.len())
            && self
                .paths
                .iter()
                .chain([&self.object_text.provider])
                .all(|i| *i == usize::MAX || (*i != 15 && *i < self.profiles.len()))
    }
    fn route(&self, id: usize, pair: &str, probe: bool) -> Route {
        let backup = self.backup;
        Route {
            pair: pair.into(),
            probe,
            catalog: false,
            profile: self.profiles[id].clone(),
            cpu: !probe && backup == 15,
            fallback: (!probe && backup > 0 && backup != 15 && backup != id)
                .then(|| self.profiles[backup].clone()),
        }
    }
}
// Older builds reject the entire settings file if any profile exceeds 4096.
// Keep the serialized budget readable by earlier builds.
#[derive(Serialize, Deserialize)]
struct SavedSettings {
    #[serde(flatten)]
    settings: Settings,
    #[serde(default)]
    extended_limits: Option<Vec<usize>>,
}
impl SavedSettings {
    fn from_settings(mut settings: Settings) -> Self {
        let mut extended = Vec::new();
        for (index, profile) in settings.profiles.iter_mut().enumerate() {
            if profile.tokens > 4096 {
                extended.push(index);
                profile.tokens = 4096;
            }
        }
        Self { settings, extended_limits: Some(extended) }
    }
    fn restore(mut self) -> Settings {
        for profile in &mut self.settings.profiles {
            if (2..=10).contains(&profile.id) {
                profile.tokens = LLM_TOKENS;
            }
        }
        self.settings
    }
}

// Encrypt the complete endpoint/key binding for the current Windows user.
fn protect(bytes: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    protect_bounded(bytes, encrypt, 131072)
}

pub(crate) fn protect_cache(bytes: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    protect_bounded(bytes, encrypt, 8 << 20)
}

fn protect_bounded(bytes: &[u8], encrypt: bool, limit: usize) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    if bytes.is_empty() || bytes.len() > limit {
        return None;
    }
    let bytes = if encrypt {
        bytes
    } else {
        let (sum, payload) = bytes.split_at_checked(32)?;
        if sum != &Sha256::digest(payload)[..] {
            return None;
        }
        payload
    };
    let src = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut _,
    };
    let mut dst = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &src,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        if ok == 0 || dst.pbData.is_null() {
            return None;
        }
        let payload_limit = if encrypt { limit - 32 } else { limit };
        if dst.cbData == 0 || dst.cbData as usize > payload_limit {
            LocalFree(dst.pbData.cast());
            return None;
        }
        let out = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        if encrypt {
            let mut sealed = Sha256::digest(&out).to_vec();
            sealed.extend_from_slice(&out);
            Some(sealed)
        } else {
            Some(out)
        }
    }
}
#[derive(Default)]
struct Stat {
    catalog_status: u32,
    models: Vec<String>,
    status: u32,
    when: Option<Instant>,
    ping: u32,
    total: u64,
    count: u64,
    tokens: u64,
    backup: bool,
}
struct State {
    settings: Settings,
    path: Option<PathBuf>,
    stats: [Stat; 49],
    dirty: bool,
    check: Vec<(usize, bool, Option<Profile>, bool)>,
    failed: bool,
    root: PathBuf,
    mode: usize,
}
impl Default for State {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            path: None,
            stats: std::array::from_fn(|_| Stat::default()),
            dirty: false,
            check: vec![],
            failed: false,
            root: PathBuf::new(),
            mode: 0,
        }
    }
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Default::default);

pub(crate) fn chat_model() -> Option<usize> {
    let st = STATE.lock().unwrap();
    let id = st.settings.selected(0);
    matches!(st.settings.profiles.get(id)?.id, 2..=10).then_some(id)
}

pub(crate) fn dictionary_route(id: usize, pair: &str) -> Option<Route> {
    let st = STATE.lock().unwrap();
    if !st.settings.saved.contains(&id) { return None; }
    let mut route = st.settings.route(id, pair, false);
    route.cpu = false;
    route.fallback = None;
    Some(route)
}

// The fixture runs synchronously on the session thread. Restore settings
// and discard the queued reachability check before polling resumes.
pub fn preview_connections(local_only: bool, render: impl FnOnce() -> i32) -> i32 {
    let old = {
        let mut state = STATE.lock().unwrap();
        let old = std::mem::take(&mut *state);
        if !local_only {
            state.settings.profiles[2].key = "fixture-key".into();
            state.settings.profiles[2].model = "model-a".into();
            state.settings.saved.push(2);
            state.settings.input = 2;
        }
        old
    };
    let result = render();
    let shown = std::mem::replace(&mut *STATE.lock().unwrap(), old);
    let cfg = shown.settings;
    if local_only {
        return if cfg.saved.is_empty() && !shown.dirty { result } else { -57 };
    }
    if cfg.saved != [2, 17] || cfg.input != 2 || cfg.output != 0 || cfg.profiles[2].model != "model-a"
        || cfg.profiles[17].model != "model-b" || cfg.profiles[17].key != "fixture-key"
    {
        return -41;
    }
    result
}

// Exercise the real popup with a saved service without changing player settings or sending requests.
pub fn preview_path(render: impl FnOnce() -> i32) -> i32 {
    let old = {
        let mut state = STATE.lock().unwrap();
        let old = std::mem::take(&mut *state);
        state.settings.saved.push(16);
        state.settings.local_backup[0] = false;
        old
    };
    let result = render();
    let shown = std::mem::replace(&mut *STATE.lock().unwrap(), old);
    let mut expected = inherit_paths();
    expected[0] = 16;
    if shown.settings.paths != expected || !shown.settings.local_backup[0] || !shown.check.is_empty() {
        return -46;
    }
    result
}

static ONLINE_OUT: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
extern "C" fn online_outgoing(dialog: bool) -> bool {
    ONLINE_OUT.load(Relaxed) & (if dialog { 128 } else { 64 }) != 0
}
pub fn outgoing_enabled() -> bool {
    ONLINE_OUT.load(Relaxed) != 0
}
pub fn observe(id: usize, r: &Reply) {
    let mut state = STATE.lock().unwrap();
    let s = &mut state.stats[id];
    s.when = Some(Instant::now());
    s.status = r.status;
    s.backup = r.backup;
    s.tokens = s.tokens.saturating_add(r.tokens);
    if r.status == 2 {
        s.total += r.ms as u64;
        s.count += 1
    } else {
        s.ping = r.ms
    }
}
#[repr(C)]
pub struct Form {
    input: u32,
    output: u32,
    backup: u32,
    format: u32,
    url: [u8; 512],
    key: [u8; 1024],
    model: [u8; 256],
}
fn p_url_empty(cfg: &Settings, id: usize) -> bool {
    cfg.profiles[id].url.is_empty()
}
fn read(b: &[u8]) -> String {
    String::from_utf8_lossy(b.split(|&v| v == 0).next().unwrap_or_default()).into_owned()
}
fn fill(out: &mut [u8], s: &str) {
    out.fill(0);
    out[..s.len()].copy_from_slice(s.as_bytes())
}
#[unsafe(no_mangle)]
unsafe extern "C" fn online_form(id: u32, data: *mut Form, action: u32) -> bool {
    unsafe { apply_form(id, data, action, None) }
}

// The source slot supplies defaults only. Allocate a destination on Save so
// closing the form never creates a connection or changes a live route.
#[unsafe(no_mangle)]
unsafe extern "C" fn online_add(source: u32, data: *mut Form) -> u32 {
    let mut slot = 0;
    unsafe { apply_form(source, data, 1, Some(&mut slot)) };
    slot
}

unsafe fn apply_form(id: u32, data: *mut Form, action: u32, created: Option<&mut u32>) -> bool {
    let id = id as usize;
    if !(1..49).contains(&id) || data.is_null() {
        return false;
    }
    let f = unsafe { &mut *data };
    let mut st = STATE.lock().unwrap();
    let s = &mut st.settings;
    let Some(p) = s.profiles.get(id) else {
        return false;
    };
    if action == 0 {
        f.input = s.input as _;
        f.output = s.output as _;
        f.backup = s.backup as _;
        f.format = p.format as _;
        fill(&mut f.url, &p.url);
        fill(&mut f.key, &p.key);
        fill(&mut f.model, &p.model);
        return true;
    }
    if action == 5 {
        let missing = if read(&f.url).is_empty() {
            10
        } else if read(&f.key).is_empty() && !matches!(p.id, 8..=10 | 14 | 16) {
            3
        } else {
            8
        };
        st.stats[id].status = missing;
        return false;
    }
    if matches!(action, 1 | 6 | 7 | 8) {
        let mut next = s.clone();

        let url = read(&f.url);
        let key = read(&f.key);
        if p.url != url && !key.is_empty() && key == p.key {
            return false;
        }
        let profile = Profile {
            id: p.id,
            url,
            key,
            model: read(&f.model),
            tokens: if (2..=10).contains(&p.id) { LLM_TOKENS } else { p.tokens },
            format: f.format as _,
            completion_limit: p.completion_limit,
        };
        let mut destination = id;
        if created.is_some() && s.saved.contains(&id) && p.id != 16 {
            destination = (17..s.profiles.len())
                .find(|i| !s.saved.contains(i) && ![s.input, s.output, s.backup].contains(i)
                    && !s.paths.contains(i) && s.object_text.provider != *i)
                .unwrap_or(s.profiles.len());
        }
        if destination == next.profiles.len() {
            if destination >= 49 {
                return false;
            }
            next.profiles.push(profile);
        } else {
            next.profiles[destination] = profile;
        }
        if !next.valid() {
            return false;
        }
        // Preview the edited profile without changing active translation routes.
        if action != 1 {
            if action == 6 {
                // A manual catalog refresh supersedes a queued catalog, even during a ping.
                st.check.retain(|(slot, _, _, catalog)| *slot != id || !catalog);
                st.stats[id].catalog_status = 14;
                st.stats[id].models.clear();
                next.profiles[id].model.clear();
            } else if st.stats[id].status == 14 {
                return false;
            }
            st.stats[id].status = 14;
            st.check.push((
                id,
                action == 7,
                Some(next.profiles[id].clone()),
                action == 6,
            ));
            return true;
        }
        let id = destination;
        if let Some(slot) = created {
            *slot = id as u32;
        }
        if !next.saved.contains(&id) {
            next.saved.push(id);
        } else if serde_json::to_vec(&next).ok() == serde_json::to_vec(s).ok() {
            return true;
        }
        let edited = next.profiles.get(id) != s.profiles.get(id);
        st.settings = next;
        st.dirty = true;
        if edited {
            st.check.retain(|(slot, _, _, _)| *slot != id);
            st.stats[id] = Stat::default();
        }
    }
    if action == 2 || action == 4 {
        if p_url_empty(&st.settings, id) {
            st.stats[id].status = 10;
            return false;
        }
        if action == 4
            && st.stats[id]
                .when
                .is_some_and(|t| t.elapsed().as_secs() < 300)
        {
            return true;
        }
        if st.stats[id].status != 14 {
            st.stats[id].status = 14;
            st.check.push((id, false, None, false))
        }
    }
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn online_stats(id: u32, out: *mut u32) {
    let st = STATE.lock().unwrap();
    let Some(s) = st.stats.get(id as usize) else {
        return;
    };
    let data = [
        s.status,
        s.ping,
        s.total.checked_div(s.count).unwrap_or_default() as _,
        s.tokens.min(u32::MAX as u64) as _,
        s.when.map_or(0, |t| t.elapsed().as_secs() as u32),
        s.backup as _,
        st.failed as _,
        st.settings.input as _,
        st.settings.output as _,
    ];
    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out, data.len()) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn online_models(id: u32, out: *mut u8, cap: usize, status: *mut u32) -> usize {
    let st = STATE.lock().unwrap();
    let Some(s) = st.stats.get(id as usize) else {
        return 0;
    };
    if out.is_null() || status.is_null() || cap != 2048 * 256 {
        return 0;
    }
    unsafe { *status = s.catalog_status; }
    for (i, model) in s.models.iter().take(2048).enumerate() {
        unsafe { fill(std::slice::from_raw_parts_mut(out.add(i * 256), 256), model) }
    }
    s.models.len().min(2048)
}
#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Owner {
    Network,
    Cpu,
    Installed,
}

pub struct Session {
    object_text: bool,
    cfg: Settings,
    checks: Vec<(usize, Service, Instant, bool)>,
    mode: usize,
}
impl Session {
    pub fn new(dir: Option<&Path>) -> Self {
        let path = dir.map(|d| d.join("online-v1.dpapi"));
        let settings = path
            .as_ref()
            .filter(|p| p.metadata().is_ok_and(|m| m.len() <= 524288))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<Vec<u8>>(&s).ok())
            .and_then(|v| protect(&v, false))
            .and_then(|v| serde_json::from_slice::<SavedSettings>(&v).ok())
            .map(SavedSettings::restore)
            .map(|mut cfg: Settings| {
                if cfg.profiles.len() == 15 {
                    cfg.profiles.push(Profile::preset(15));
                    cfg.profiles.push(Profile::preset(16));
                }
                if cfg.saved.is_empty() {
                    cfg.saved = (1..cfg.profiles.len())
                        .filter(|&i| {
                            i != 15
                                && (!cfg.profiles[i].key.is_empty()
                                    || !cfg.profiles[i].model.is_empty())
                        })
                        .collect();
                }
                cfg
            })
            .filter(Settings::valid)
            .unwrap_or_default();
        *STATE.lock().unwrap() = State {
            settings: settings.clone(),
            path,
            ..Default::default()
        };
        let session = Self {
            object_text: false,
            cfg: settings,
            checks: vec![],
            mode: 0,
        };
        session.publish_routes();
        session
    }
    fn publish_routes(&self) {
        ONLINE_OUT.store(u32::from(!self.local_paths().0 & OUTGOING), Relaxed);
    }
    // A disabled material adapter must not start a local model for an online player.
    pub fn set_object_text(&mut self, enabled: bool) {
        self.object_text = enabled;
    }
    pub fn enabled(&self, out: bool) -> bool {
        (0..PATH_COUNT)
            .filter(|&i| outgoing(i) == out && (i != OBJECT_TEXT || self.object_text))
            .all(|i| self.cfg.selected(i) != 0 && !self.cfg.path(i).1)
    }
    pub fn local_paths(&self) -> Changes {
        Changes((0..PATH_COUNT).fold(0, |mask, i| {
            if (i != OBJECT_TEXT || self.object_text) && self.cfg.selected(i) == 0 {
                mask | (1 << i)
            } else {
                mask
            }
        }))
    }

    pub fn owner(&self, out: bool) -> Owner {
        // Fully online outgoing routes can still use a local preview. Preview with an
        // installed CPU model without enabling downloads or delivery fallback.
        if out && self.enabled(true) {
            Owner::Installed
        } else if self.enabled(out) {
            Owner::Network
        } else if self.local_paths().0 & (if out { OUTGOING } else { INCOMING }) != 0 {
            Owner::Cpu
        } else {
            Owner::Installed
        }
    }

    pub fn launch(&self, root: &Path, pair: &'static str, out: bool) -> Option<Service> {
        let owner = self.owner(out);
        let service = match owner {
            Owner::Network => Service::network(root.into(), pair, self.cfg.route(0, pair, false)),
            Owner::Cpu => Service::launch(root.into(), pair, false),
            Owner::Installed => Service::installed(root.into(), pair),
        };
        service.map(|mut s| {
            s.hub_owner = true;
            s.local_unavailable = owner == Owner::Network;
            s
        })
    }

    pub fn tick(&mut self, root: &Path, mode: usize) -> Changes {
        let mut st = STATE.lock().unwrap();
        st.root = root.into();
        st.mode = mode;
        let changed = std::mem::take(&mut st.dirty);
        let routes = if changed {
            self.cfg.changes(&st.settings)
        } else {
            Changes::default()
        };
        if changed || mode != self.mode || PATH_CONTEXT.with(|c| c.borrow().is_none()) {
            PATH_CONTEXT.with(|c| {
                *c.borrow_mut() = Some((std::rc::Rc::new(st.settings.clone()), root.into(), mode))
            });
        }
        if changed || mode != self.mode {
            let reset = |id: usize| {
                mode != self.mode || self.cfg.profiles.get(id) != st.settings.profiles.get(id)
            };
            let reset: [bool; 49] = std::array::from_fn(reset);
            self.checks.retain(|(id, _, _, _)| !reset[*id]);
            self.mode = mode;
            let mut pending = [false; 49];
            for (id, _, _, _) in &st.check {
                pending[*id] = true;
            }
            for (i, s) in st.stats.iter_mut().enumerate() {
                if reset[i] && !pending[i] {
                    *s = Stat::default()
                }
            }
        }
        if changed {
            self.cfg = st.settings.clone();
            self.publish_routes();
            let path = st.path.clone();
            drop(st);
            let saved = path.and_then(|path| {
                let saved = SavedSettings::from_settings(self.cfg.clone());
                let bytes = protect(&serde_json::to_vec(&saved).ok()?, true)?;
                preferences::save(&path, &serde_json::to_string(&bytes).ok()?).ok()
            });
            st = STATE.lock().unwrap();
            st.failed = saved.is_none();
        }
        let pair = crate::view::MODES[mode].0;
        self.checks.retain(|(id, _, _, catalog)| {
            !*catalog || !st.check.iter().any(|(slot, _, _, refresh)| *refresh && slot == id)
        });
        while self.checks.len() < 3 {
            let Some((id, test, edited, catalog)) = st.check.pop() else {
                break;
            };
            let pair = if pair.is_empty() { "en-ru" } else { pair };
            let mut route = self.cfg.route(id, pair, !test);
            if let Some(p) = edited {
                route.profile = p;
            }
            route.catalog = catalog;
            route.fallback = None;
            route.cpu = false;
            if let Some(mut worker) = Service::network(root.into(), pair, route) {
                worker.remote = Some(id);
                self.checks.push((id, worker, Instant::now(), catalog))
            } else {
                if catalog { st.stats[id].catalog_status = 13; }
                st.stats[id].status = 13
            }
        }
        drop(st);
        self.checks.retain_mut(|(id, s, start, catalog)| {
            if !s.poll() || start.elapsed().as_secs() > 14 {
                if *catalog { STATE.lock().unwrap().stats[*id].catalog_status = 13; }
                observe(
                    *id,
                    &Reply {
                        status: 13,
                        ..Default::default()
                    },
                );
                return false;
            }
            if let Some(report) = s.report.take() {
                if *catalog {
                    let mut state = STATE.lock().unwrap();
                    if !state.check.iter().any(|(slot, _, _, refresh)| *refresh && slot == id) {
                        state.stats[*id].catalog_status = report.status;
                        state.stats[*id].models = report.models;
                    }
                }
                return false;
            }
            if s.available() {
                s.request("Hello")
            }
            true
        });
        routes
    }
}
#[test]
fn cache_capacity_does_not_expand_encrypted_profile_limits() {
    let bytes = vec![b'x'; 150_000];
    assert!(protect(&bytes, true).is_none());
    let sealed = protect_cache(&bytes, true).unwrap();
    assert!(protect(&sealed, false).is_none());
    assert_eq!(protect_cache(&sealed, false).unwrap(), bytes);
    assert!(protect_cache(&vec![0; (8 << 20) + 1], true).is_none());
}

#[test]
fn encrypted_profiles_reject_damage() {
    let mut cfg = Settings::default();
    cfg.profiles[2].key = "fixture-key".into();
    let mut data = protect(&serde_json::to_vec(&cfg).unwrap(), true).unwrap();
    assert!(!data.windows(11).any(|w| w == b"fixture-key"));
    let restored: Settings = serde_json::from_slice(&protect(&data, false).unwrap()).unwrap();
    assert!(restored.valid());
    assert_eq!(restored.profiles[2].key, "fixture-key");
    for i in [10, 42, data.len() / 2, data.len() - 1] {
        data[i] ^= 1;
        assert!(protect(&data, false).is_none());
        data[i] ^= 1;
    }
}

#[repr(C)]
pub struct Hub {
    input: u32,
    output: u32,
    path: [u32; PATH_COUNT],
    backup: [u32; PATH_COUNT],
}
#[unsafe(no_mangle)]
unsafe extern "C" fn online_hub(out: *mut Hub, write: bool) -> bool {
    if out.is_null() {
        return false;
    }
    let data = unsafe { &mut *out };
    let mut st = STATE.lock().unwrap();
    if !write {
        data.input = st.settings.input as _;
        data.output = st.settings.output as _;
        for i in 0..PATH_COUNT {
            let (provider, backup) = st.settings.path(i);
            data.path[i] = provider as u32;
            data.backup[i] = u32::from(backup);
        }
        return true;
    }
    let mut cfg = st.settings.clone();
    cfg.input = data.input as _;
    cfg.output = data.output as _;
    for i in 0..PATH_COUNT {
        let provider = if data.path[i] == u32::MAX {
            usize::MAX
        } else {
            data.path[i] as _
        };
        let local_backup = data.backup[i] != 0;
        if i == OBJECT_TEXT {
            cfg.object_text = ObjectRoute { provider, local_backup };
        } else {
            cfg.paths[i] = provider;
            cfg.local_backup[i] = local_backup;
        }
    }
    if !cfg.valid() {
        return false;
    }
    st.settings = cfg;
    st.dirty = true;
    true
}
#[repr(C)]
pub struct Entry {
    slot: u32,
    kind: u32,
    name: [u8; 384],
}
#[unsafe(no_mangle)]
unsafe extern "C" fn online_entries(out: *mut Entry, cap: usize) -> usize {
    let st = STATE.lock().unwrap();
    if out.is_null() || cap != 49 {
        return 0;
    }
    for (n, &i) in st.settings.saved.iter().enumerate() {
        let p = &st.settings.profiles[i];
        let e = unsafe { &mut *out.add(n) };
        e.slot = i as _;
        e.kind = p.id as _;
        fill(&mut e.name, &p.model);
    }
    st.settings.saved.len()
}
thread_local! {
    static PATH_CONTEXT: std::cell::RefCell<Option<(std::rc::Rc<Settings>, PathBuf, usize)>> =
        const { std::cell::RefCell::new(None) };
    static CHAT_HISTORY: std::cell::RefCell<Vec<Reference>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    static DRAFT_CONTEXT: std::cell::RefCell<Option<(u32,u16,Option<String>)>> = const { std::cell::RefCell::new(None) };
}
pub(crate) fn set_draft_context(revision: u32, surface: u16, prompt: Option<String>) {
    DRAFT_CONTEXT.with_borrow_mut(|v| *v = Some((revision, surface, prompt)));
}
pub(crate) fn draft_context(surface: u16, keys: &[String]) -> Vec<Reference> {
    let mut rows = chat_context(keys);
    if surface == 128
        && let Some(text) = DRAFT_CONTEXT.with_borrow(|v| v.as_ref()?.2.clone())
    {
        for (row, line) in text.lines().enumerate() {
            if !line.trim().is_empty() {
                rows.push(Reference {
                    text: line.into(),
                    prefix: None,
                    field: Some(Field {
                        document: 0,
                        role: Role::Body,
                        row,
                        column: 0,
                    }),
                });
            }
        }
    }
    rows
}
pub(crate) fn draft_revision() -> Option<(u32, u16)> {
    DRAFT_CONTEXT.with_borrow(|v| v.as_ref().map(|(r, s, _)| (*r, *s)))
}

pub(crate) const HEADING_LIMIT: usize = 6;

pub(crate) fn chat_body(row: &crate::client::Row, page: samp_text::Page) -> Option<String> {
    let doc = samp_text::Document::new(&row.body, page, &[]).ok()?;
    visible_document(&doc)
}

pub(crate) fn visible_document(doc: &samp_text::Document) -> Option<String> {
    use samp_text::Kind;
    let mut plain = String::new();
    for (kind, span) in doc.spans() {
        match kind {
            Kind::Color(_) => {}
            Kind::Control | Kind::Tab | Kind::Newline => plain.push(' '),
            _ => plain.push_str(span),
        }
    }
    let text = plain.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

// Read original chat bodies before the display pass. Editor submissions and
// translated display runs are not history sources.
pub(crate) fn update_chat_history(rows: &[crate::client::Row], page: samp_text::Page) {
    crate::memory::reset_history();
    CHAT_HISTORY.with_borrow_mut(|chat| {
        chat.clear();
        if rows.is_empty() || !PATH_CONTEXT.with_borrow(|path| {
            path.as_ref().is_some_and(|(cfg, _, _)| {
                [0, 6, 7].into_iter().any(|i| matches!(cfg.profiles[cfg.selected(i)].id, 2..=10))
            })
        }) {
            return;
        }
        for row in rows.iter().rev() {
            let Some(text) = chat_body(row, page) else { continue };
            // Native entries include a trailing colon. The SDK observer sees
            // the prefix before CChat adds it. Never extract one from the body.
            let prefix = page.decode(&row.prefix).ok().and_then(|raw| {
                let name = raw.trim().trim_end_matches(':').trim_end();
                (!name.is_empty() && !name.chars().any(char::is_control)).then(|| name.to_owned())
            });
            chat.push(Reference { text, prefix, field: None });
        }
    });
}

pub(crate) fn visible_key(key: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    match key.strip_prefix(crate::alignment::ALIGNED) {
        Some(runs) => Cow::Owned(runs.replace('\x1f', "")),
        None => Cow::Borrowed(key),
    }
}

pub(crate) fn with_chat_history<T>(f: impl FnOnce(&[Reference]) -> T) -> T {
    CHAT_HISTORY.with_borrow(|chat| f(chat))
}

pub(crate) fn chat_context(targets: &[String]) -> Vec<Reference> {
    CHAT_HISTORY.with_borrow(|chat| {
        // Compare the visible text of styled and plain targets alike.
        let pending: std::collections::HashSet<_> =
            targets.iter().map(|key| visible_key(key)).collect();
        let mut result: Vec<_> = chat.iter()
            .filter(|row| !pending.contains(row.text.as_str()))
            .cloned()
            .collect();
        result.reverse();
        result
    })
}
pub(crate) fn alternate(root: &Path, pair: &'static str, network: bool) -> Option<Service> {
    if !network {
        return Service::installed(root.into(), pair);
    }
    let cfg = PATH_CONTEXT.with_borrow(|context| context.as_ref().map(|c| c.0.clone()))?;
    let mut service = Service::network(root.into(), pair, cfg.route(0, pair, false))?;
    service.local_unavailable = true;
    Some(service)
}

pub fn prepare_path(service: &mut Service, source: u16) {
    let index = match source {
        1 => 0,
        2 => 1,
        4 => 2,
        8 => 3,
        16 => 4,
        32 => 5,
        128 => 7,
        256 => OBJECT_TEXT,
        _ => 6,
    };
    let context = PATH_CONTEXT.with(|c| c.borrow().clone());
    let Some((cfg, root, mode)) = context else {
        return;
    };
    if root.as_os_str().is_empty() {
        return;
    }
    let id = cfg.selected(index);
    service.selected = source;
    service.local_fallback = cfg.path(index).1;
    if id == 0 {
        return;
    }
    if service
        .path_errors
        .get(&source)
        .is_some_and(|t| t.elapsed().as_secs() < 10)
    {
        return;
    }
    service.path_errors.remove(&source);
    if !service.paths.contains_key(&source) {
        let pair = if outgoing(index) {
            crate::view::MODES[mode].1
        } else {
            // A foreign utterance has its own source, including for online providers.
            crate::view::MODES.iter().find(|pair| pair.0.split_once('-') == Some(service.languages))
                .map_or(crate::view::MODES[mode].0, |pair| pair.0)
        };
        let mut route = cfg.route(id, pair, false);
        route.cpu = false;
        route.fallback = None;
        if let Some(mut worker) = Service::network(root.clone(), pair, route) {
            worker.remote = Some(id);
            service.paths.insert(source, Box::new(worker));
        } else {
            service.path_errors.insert(source, Instant::now());
        }
    }
    // Service::poll drains children once per session pass. Polling on every
    // field would flush a partially collected window before its siblings.
}

#[unsafe(no_mangle)]
extern "C" fn online_kind(slot: u32) -> u32 {
    STATE
        .lock()
        .unwrap()
        .settings
        .profiles
        .get(slot as usize)
        .map_or(0, |p| p.id as _)
}

#[unsafe(no_mangle)]
extern "C" fn online_remove(slot: u32) {
    let mut st = STATE.lock().unwrap();
    let id = slot as usize;
    st.settings.saved.retain(|i| *i != id);
    if st.settings.input == id {
        st.settings.input = 0
    }
    if st.settings.output == id {
        st.settings.output = 0
    }
    let cfg = &mut st.settings;
    for route in cfg.paths.iter_mut().chain([&mut cfg.object_text.provider]) {
        if *route == id {
            *route = usize::MAX
        }
    }
    if id < st.settings.profiles.len() {
        let kind = st.settings.profiles[id].id;
        st.settings.profiles[id] = Profile::preset(kind);
    }
    st.dirty = true;
}
