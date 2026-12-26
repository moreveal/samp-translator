use sha2::{Digest, Sha256};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::ptr::null;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{JobObjects::*, Threading::CREATE_NO_WINDOW},
};

const BIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/worker.bin"));
// A 32-bit process with a large address space can get a thread stack
// above 2 GiB. Some process creation callbacks sign-extend stack arguments
// on the way to 64-bit Windows. Keep launches on one early, checked stack.
type Launch = (Command, SyncSender<std::io::Result<std::process::Child>>);
static LAUNCHER: std::sync::OnceLock<Option<SyncSender<Launch>>> = std::sync::OnceLock::new();

fn compatible_stack() -> bool {
    let marker = 0u8;
    std::ptr::addr_of!(marker) as usize <= i32::MAX as usize
}

fn start_launcher() -> Option<SyncSender<Launch>> {
    // Smaller reservations can fit where a full default stack cannot.
    for size in [1024 * 1024, 512 * 1024, 256 * 1024] {
        let (tx, rx) = mpsc::sync_channel::<Launch>(2);
        let (ready, status) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("samp-worker-launch".into())
            .stack_size(size)
            .spawn(move || {
                if !compatible_stack() || ready.send(()).is_err() {
                    return;
                }
                while let Ok((mut command, reply)) = rx.recv() {
                    if let Err(mpsc::SendError(Ok(mut child))) = reply.send(command.spawn()) {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            });
        if thread.is_ok() && status.recv().is_ok() {
            return Some(tx);
        }
    }
    None
}

pub fn prepare_launcher() {
    LAUNCHER.get_or_init(start_launcher);
}

fn launch_worker(mut cmd: Command) -> Option<std::process::Child> {
    match LAUNCHER.get() {
        Some(Some(queue)) => {
            let (reply, result) = mpsc::sync_channel(0);
            queue.send((cmd, reply)).ok()?;
            result.recv().ok()?.ok()
        }
        // Standalone tests and preview do not install a permanent thread.
        None => cmd.spawn().ok(),
        Some(None) if compatible_stack() => cmd.spawn().ok(),
        Some(None) => None,
    }
}

#[test]
fn launcher_reuses_checked_stack_and_preserves_pipes() {
    let queue = start_launcher().expect("compatible worker launch stack");
    for _ in 0..2 {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.arg("--list")
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let (reply, result) = mpsc::sync_channel(0);
        queue.send((cmd, reply)).unwrap();
        let child = result
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("launcher_reuses_checked_stack"));
    }
}

struct Job(HANDLE);
// Kernel job handles are process-wide. Arc keeps the handle valid across assignment.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Job {
    fn new() -> Option<Self> {
        unsafe {
            let job = Self(CreateJobObjectW(null(), null()));
            if job.0.is_null() {
                std::mem::forget(job);
                return None;
            }
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            (SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            ) != 0)
                .then_some(job)
        }
    }
}
const MAX_WORKER_SIZE: usize = 8 << 20;

fn cleanup_workers(root: &std::path::Path, current: &std::path::Path) {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(id) = name
            .strip_prefix("runtime-")
            .and_then(|s| s.strip_suffix(".exe"))
        else {
            continue;
        };
        if path == current
            || id.len() != 16
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !entry.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        // Skip busy files and retry on the next launch.
        let Ok(file) = fs::OpenOptions::new().read(true).share_mode(0).open(&path) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file
            .take(MAX_WORKER_SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .is_ok()
            && bytes.len() <= MAX_WORKER_SIZE
            && bytes.starts_with(b"MZ")
            && &format!("{:x}", Sha256::digest(&bytes))[..16] == id
        {
            let _ = fs::remove_file(path);
        }
    }
}

fn unpack(root: &std::path::Path) -> Option<PathBuf> {
    static EXTRACTION: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = EXTRACTION.lock().ok()?;
    fs::create_dir_all(root).ok()?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(BIN, MAX_WORKER_SIZE).ok()?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let path = root.join(format!("runtime-{}.exe", &hash[..16]));
    let matches = |file: &std::path::Path| {
        use std::io::Read;
        let Ok(input) = fs::File::open(file) else {
            return false;
        };
        let mut reader = BufReader::new(input);
        let mut buf = [0; 8192];
        for chunk in bytes.chunks(buf.len()) {
            let block = &mut buf[..chunk.len()];
            if reader.read_exact(block).is_err() || block != chunk {
                return false;
            }
        }
        reader.fill_buf().is_ok_and(|tail| tail.is_empty())
    };
    if matches(&path) {
        return Some(path);
    }
    // Ignore stale partial files. Only remove a file this call created.
    for attempt in 0..16 {
        let temp = path.with_extension(format!("{}.{attempt}.tmp", std::process::id()));
        let mut file = match fs::File::create_new(&temp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => break,
        };
        let written = file.write_all(&bytes).and_then(|_| file.sync_all()).is_ok();
        drop(file);
        if !written || !matches(&temp) || fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
        }
        break;
    }
    // A different game process may have published the same worker first.
    matches(&path).then_some(path)
}
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
// Bound integers are validated separately. A target word can include digits
// (e.g. Korean month names). Reject standalone numbers and new markup.
pub(crate) fn valid_translation(value: &str) -> bool {
    if value.trim().is_empty()
        || value.len() > 1024
        || value.contains(['{', '}', '/'])
        || value.chars().any(char::is_control)
    {
        return false;
    }
    let mut chars = value.chars().peekable();
    let mut prev_letter = false;
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            while chars.next_if(char::is_ascii_digit).is_some() {}
            if !prev_letter && !chars.peek().is_some_and(|c| c.is_alphabetic()) {
                return false;
            }
        }
        prev_letter = c.is_alphabetic();
    }
    true
}
// A cache hit bypasses the worker's response checks. Bind the stored bytes
// to their exact input so a damaged entry or swapped value becomes a miss.
// This is an in-memory consistency check, with no persisted player text.
#[derive(Default)]
pub(crate) struct Answers {
    items: std::collections::HashMap<String, (String, u64, std::cell::Cell<u64>, usize)>,
    clock: std::cell::Cell<u64>,
    bytes: usize,
}
const ANSWER_BYTES: usize = 1024 * 1024;
pub(crate) const ANSWER_COUNT: usize = 1024;

impl Answers {
    fn stamp(key: &str, value: &str) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (key, value).hash(&mut h);
        h.finish()
    }

    fn charge(key: &String, value: &String) -> usize {
        key.capacity()
            + value.capacity()
            + size_of::<(String, (String, u64, std::cell::Cell<u64>, usize))>()
            + 24
    }
    fn remove(&mut self, key: &str) {
        if let Some((_, (_, _, _, charge))) = self.items.remove_entry(key) {
            self.bytes -= charge;
        }
    }
    fn clear(&mut self) {
        self.items.clear();
        self.bytes = 0;
    }
    fn insert(&mut self, key: String, value: String) -> Vec<String> {
        self.remove(&key);
        let charge = Self::charge(&key, &value);
        let mut removed = Vec::new();
        if charge > ANSWER_BYTES {
            return removed;
        }
        while self.items.len() >= ANSWER_COUNT || self.bytes + charge > ANSWER_BYTES {
            let Some(old) = self
                .items
                .iter()
                .min_by_key(|(_, (_, _, used, _))| used.get())
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.remove(&old);
            removed.push(old);
        }
        let stamp = Self::stamp(&key, &value);
        let used = self.clock.get().wrapping_add(1);
        self.clock.set(used);
        self.bytes += charge;
        self.items
            .insert(key, (value, stamp, std::cell::Cell::new(used), charge));
        removed
    }
    pub(crate) fn get(&self, key: &str) -> Option<&String> {
        let (value, stamp, used, _) = self.items.get(key)?;
        if Self::stamp(key, value) != *stamp {
            return None;
        }
        let now = self.clock.get().wrapping_add(1);
        self.clock.set(now);
        used.set(now);
        Some(value)
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn keys(&self) -> impl Iterator<Item = &String> {
        self.items.keys()
    }

    #[cfg(test)]
    pub(crate) fn payload(&self) -> usize {
        self.items
            .iter()
            .map(|(key, (value, _, _, _))| key.len() + value.len() + size_of::<u64>())
            .sum()
    }

    #[cfg(test)]
    pub(crate) fn damage(&mut self, key: &str) {
        self.items.get_mut(key).unwrap().0.push('!');
    }
}

#[cfg(test)]
impl std::ops::Index<&str> for Answers {
    type Output = String;
    fn index(&self, key: &str) -> &String {
        self.get(key).unwrap()
    }
}

mod batch;

pub struct Service {
    llm: Option<batch::Queue>,
    pub hub_owner: bool,
    pub local_unavailable: bool,
    pub paths: std::collections::HashMap<u8, Box<Service>>,
    pub path_errors: std::collections::HashMap<u8, Instant>,
    pub selected: u8,
    pub local_fallback: bool,
    pub shared: bool,
    pub remote: Option<usize>,
    pub report: Option<crate::contract::Reply>,
    retry_at: Option<Instant>,
    reverse: bool,
    pub beam_search: bool,
    progress: Arc<AtomicU32>,
    tx: SyncSender<(String, bool, bool)>,
    preview: Arc<std::sync::Mutex<Option<(String, String)>>>,
    rx: Receiver<String>,
    _job: std::sync::Arc<Job>,
    pub ready: bool,
    pub failed: std::collections::HashSet<String>,
    pub cache: Answers,
    pub history: crate::view::History,
    pub revision: u64,
    pub structure: crate::structure::Observer,
    boundaries: std::collections::HashMap<String, (u8, usize)>,
    pending: Option<String>,
    obsolete: bool,
    started: Instant,
}
// Set only when attached to a game. Standalone previews and benchmarks own
// their model roots and must never import from or populate player storage.
static PLAYER_MODELS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

fn shared_storage(base: &std::path::Path) -> Option<PathBuf> {
    if !base.is_absolute() {
        return None;
    }
    let dir = base.join("SAMPTranslator/models");
    std::fs::create_dir_all(&dir).ok()?;
    // A pre-existing directory can still deny writes. Probe only our own file.
    let probe = dir.join(format!(".write-{}", std::process::id()));
    let file = std::fs::File::create_new(&probe).ok()?;
    drop(file);
    let _ = std::fs::remove_file(probe);
    Some(dir)
}

pub fn probe_gpu(root: &std::path::Path) -> Option<bool> {
    let mut cmd = Command::new(unpack(root)?);
    cmd.arg(models(root))
        .arg("gpu-check")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    let job = Job::new()?;
    let mut child = launch_worker(cmd)?;
    if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) } == 0 {
        return None;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(12) {
        if let Some(status) = child.try_wait().ok()? {
            return match status.code() {
                Some(0) => Some(true),
                Some(42) => Some(false),
                _ => None,
            };
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

pub fn init_player_models() {
    if let Some(base) = std::env::var_os("LOCALAPPDATA")
        && let Some(dir) = shared_storage(std::path::Path::new(&base))
    {
        let _ = PLAYER_MODELS.set(dir);
    }
}

pub fn models(root: &std::path::Path) -> PathBuf {
    PLAYER_MODELS
        .get()
        .cloned()
        .unwrap_or_else(|| root.join("models"))
}

#[test]
fn game_storage_is_shared_but_demos_are_isolated() {
    let base = std::env::temp_dir().join(format!("samp-models-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let dir = shared_storage(&base).unwrap();
    assert_eq!(dir, base.join("SAMPTranslator/models"));
    assert_eq!(shared_storage(&base).as_ref(), Some(&dir));
    assert_ne!(models(&base), dir);
    assert!(shared_storage(std::path::Path::new("relative")).is_none());
    std::fs::remove_dir(&dir).unwrap();
    std::fs::write(&dir, b"blocked").unwrap();
    assert!(shared_storage(&base).is_none());
    assert_eq!(std::fs::read(&dir).unwrap(), b"blocked");
    std::fs::remove_file(&dir).unwrap();
    std::fs::remove_dir(base.join("SAMPTranslator")).unwrap();
    std::fs::remove_dir(base).unwrap();
}

impl Service {
    pub fn launch(root: PathBuf, pair: &'static str, beam_search: bool) -> Option<Self> {
        Self::spawn(root, pair, beam_search, None, false, None).map(|p| p.0)
    }
    pub fn installed(root: PathBuf, pair: &'static str) -> Option<Self> {
        Self::spawn(root, pair, false, None, true, None).map(|p| p.0)
    }
    pub fn madlad(
        root: PathBuf,
        pair: &'static str,
        allow: bool,
        stats: Arc<crate::accelerator::Meter>,
    ) -> Option<(Self, Self)> {
        let (a, b) = Self::spawn(root, pair, false, Some((allow, stats)), false, None)?;
        Some((a, b?))
    }
    pub fn network(
        root: PathBuf,
        pair: &'static str,
        route: crate::contract::Route,
    ) -> Option<Self> {
        Self::spawn(root, pair, false, None, true, Some(route)).map(|p| p.0)
    }
    fn spawn(
        root: PathBuf,
        pair: &'static str,
        beam_search: bool,
        gpu: Option<(bool, Arc<crate::accelerator::Meter>)>,
        offline: bool,
        network: Option<crate::contract::Route>,
    ) -> Option<(Self, Option<Self>)> {
        let (src, dst) = pair.split_once('-')?;
        let shared = gpu.is_some();
        let remote = network.as_ref().map(|n| n.profile.id);
        let mut llm = network.as_ref().and_then(batch::Queue::new);
        let pipelined = llm.is_some();
        let progress = Arc::new(AtomicU32::new(0));
        let meter = progress.clone();
        let job = Arc::new(Job::new()?);
        let weak = Arc::downgrade(&job);
        let (tx, requests) = mpsc::sync_channel::<(String, bool, bool)>(if pipelined {
            crate::contract::PARALLEL
        } else {
            2
        });
        let preview = Arc::new(std::sync::Mutex::new(None));
        let snapshots = preview.clone();
        let (results, rx) = mpsc::sync_channel(2);
        let (back, rx2) = mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("samp-translation".into())
            .spawn(move || -> Option<()> {
                let exe = unpack(&root)?;
                let bootstrap = weak.upgrade()?;
                let mut cmd = Command::new(&exe);
                let storage = models(&root);
                cmd.arg(&storage);
                if network.is_some() {
                    cmd.arg("online");
                    if pipelined {
                        cmd.arg("batch");
                    }
                } else if let Some((allow, _)) = gpu.as_ref() {
                    cmd.arg("madlad")
                        .arg(if *allow { "install" } else { "offline" });
                } else {
                    cmd.arg(pair).arg(if offline {
                        "offline"
                    } else if beam_search {
                        "beam3"
                    } else {
                        "fast"
                    });
                }
                let legacy = root.join("models");
                if storage != legacy && legacy.is_dir() {
                    cmd.arg("--import-models").arg(legacy);
                }
                cmd.stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW);
                let mut child = launch_worker(cmd)?;
                if unsafe { AssignProcessToJobObject(bootstrap.0, child.as_raw_handle()) } == 0 {
                    let _ = child.kill();
                    return None;
                }
                drop(bootstrap);
                cleanup_workers(&root, &exe);
                let mut input = child.stdin.take()?;
                let mut output = BufReader::new(child.stdout.take()?).lines();
                if let Some(profile) = network {
                    writeln!(input, "{}", serde_json::to_string(&profile).ok()?).ok()?;
                    input.flush().ok()?;
                }
                if shared {
                    writeln!(input, "START").ok()?;
                }
                loop {
                    let line = output.next()?.ok()?;
                    if line == "READY" {
                        results.send(line).ok()?;
                        break;
                    }
                    if let Some((_, stats)) = &gpu {
                        stats.update(&line);
                        if line.starts_with("ERROR ") {
                            let _ = fs::write(root.join("gpu.log"), line);
                            return None;
                        }
                    } else {
                        let n = line.strip_prefix("PROGRESS ")?;
                        meter.store(1 + n.parse::<u32>().ok()?.min(99), Ordering::Relaxed);
                    }
                }
                if pipelined {
                    // The reader can receive completions out of order while the writer feeds new work.
                    std::thread::Builder::new()
                        .name("llm-input".into())
                        .spawn(move || {
                            for (msg, _, _) in requests {
                                if writeln!(input, "{msg}").is_err() || input.flush().is_err() {
                                    break;
                                }
                            }
                        })
                        .ok()?;
                    for line in output {
                        results.send(line.ok()?).ok()?;
                    }
                    return Some(());
                }
                let mut times = std::collections::VecDeque::new();
                loop {
                    let (msg, live, reverse) = match requests.recv_timeout(Duration::from_secs(1)) {
                        Ok(x) => x,
                        Err(mpsc::RecvTimeoutError::Timeout)
                            if child.try_wait().ok()?.is_none() =>
                        {
                            continue;
                        }
                        _ => break,
                    };
                    let now = Instant::now();
                    if shared {
                        let (from, to) = if reverse { (dst, src) } else { (src, dst) };
                        // Only fixed-target scoring needs the source language.
                        // Ordinary translation and draft frames stay unchanged.
                        let mode = if msg.starts_with(crate::alignment::ALIGNED) {
                            from
                        } else if live {
                            "1"
                        } else {
                            "0"
                        };
                        write!(input, "{to}\t{mode}\t").ok()?;
                    } else if live && remote.is_none() {
                        input.write_all(b"\t").ok()?;
                    }
                    writeln!(input, "{msg}").ok()?;
                    input.flush().ok()?;
                    loop {
                        let line = output.next()?.ok()?;
                        if let Some(snapshot) = line.strip_prefix('\t') {
                            if live && snapshot.len() <= 1024 {
                                *snapshots.lock().ok()? = Some((msg.clone(), snapshot.to_owned()));
                            }
                        } else {
                            if shared && line.starts_with("ERROR ") {
                                return None;
                            }
                            if let Some((_, stats)) = &gpu {
                                if times.len() == 31 {
                                    times.pop_front();
                                }
                                times.push_back(now.elapsed().as_millis() as u32);
                                let mut t = times.clone().into_iter().collect::<Vec<_>>();
                                t.sort_unstable();
                                stats.latency.store(t[t.len() / 2], Ordering::Relaxed);
                            }
                            (if reverse { &back } else { &results }).send(line).ok()?;
                            break;
                        }
                    }
                }
                Some(())
            })
            .ok()?;
        let mut make = |rx, reverse| Self {
            llm: llm.take(),
            hub_owner: false,
            local_unavailable: false,
            path_errors: Default::default(),
            paths: Default::default(),
            selected: 0,
            local_fallback: false,
            shared,
            remote,
            report: None,
            retry_at: None,
            reverse,
            beam_search,
            progress: progress.clone(),
            preview: preview.clone(),
            tx: tx.clone(),
            rx,
            _job: job.clone(),
            ready: reverse,
            failed: Default::default(),
            cache: Default::default(),
            history: Default::default(),
            revision: 0,
            structure: Default::default(),
            boundaries: Default::default(),
            pending: None,
            obsolete: false,
            started: Instant::now(),
        };
        Some((make(rx, false), shared.then(|| make(rx2, true))))
    }
    pub fn status(&self) -> i32 {
        if self.ready {
            0
        } else {
            1 + self.progress.load(Ordering::Relaxed) as i32
        }
    }
    // A worker and its pending request belong to one source. Preserve siblings.
    pub fn invalidate_paths(&mut self, mask: u8) {
        self.paths.retain(|source, _| source & mask == 0);
        self.path_errors.retain(|source, _| source & mask == 0);
        if mask & 1 != 0 {
            self.history = Default::default();
        }
    }

    pub fn take_paths(&mut self, previous: &mut Self, keep_chat: bool) {
        self.paths = std::mem::take(&mut previous.paths);
        self.path_errors = std::mem::take(&mut previous.path_errors);
        if keep_chat {
            self.history = std::mem::take(&mut previous.history);
        }
    }

    // Keep an installed model loaded across an encoding change. A pending
    // request still occupies the worker until its one final response arrives.
    pub fn reset_decoder(&mut self) {
        if let Some(queue) = &mut self.llm {
            queue.reset();
        }
        self.paths.clear();
        self.path_errors.clear();
        self.cache.clear();
        self.history = Default::default();
        self.boundaries.clear();
        self.failed.clear();
        self.structure = Default::default();
        self.obsolete = self.pending.is_some();
        if let Ok(mut snapshot) = self.preview.lock() {
            *snapshot = None;
        }
    }
    fn accept(&mut self, key: &str, value: &str) -> bool {
        let Some(fields) = key.strip_prefix(crate::alignment::ALIGNED) else {
            return valid_translation(value);
        };
        if !self.shared {
            return crate::alignment::validate(key, value);
        }
        let Some((source, target)) = crate::alignment::color_pair(fields, value) else {
            return false;
        };
        // A different segmentation can request links for an existing final.
        // Do not accept a rewrite or share a failed entry as a translation.
        if self.failed.contains(&source) {
            return false;
        }
        if let Some(known) = self.cache.get(&source) {
            return *known == target;
        }
        for old in self.cache.insert(source, target) {
            self.evict(&old);
        }
        true
    }
    pub fn poll(&mut self) -> bool {
        let mut failed_paths = Vec::new();
        for (&source, worker) in &mut self.paths {
            let before = (worker.ready, worker.revision);
            if !worker.poll() {
                failed_paths.push(source);
            }
            if before != (worker.ready, worker.revision) {
                self.revision = self.revision.wrapping_add(1);
            }
        }
        for source in failed_paths {
            self.paths.remove(&source);
            self.path_errors.insert(source, Instant::now());
            self.revision = self.revision.wrapping_add(1);
        }

        if self.retry_at.is_some_and(|t| Instant::now() >= t) {
            self.retry_at = None;
            for key in self.failed.drain() {
                self.cache.remove(&key);
            }
            self.revision = self.revision.wrapping_add(1);
        }
        if self.ready && self.llm.is_some() {
            return self.poll_llm();
        }
        match self.rx.try_recv() {
            Ok(value) if !self.ready => {
                if value != "READY" {
                    return false;
                }
                self.ready = true;
            }
            Ok(value) => {
                if let Some(key) = self.pending.take() {
                    if std::mem::take(&mut self.obsolete) {
                        self.revision = self.revision.wrapping_add(1);
                        return true;
                    }
                    let value = if let Some(id) = self.remote {
                        let Ok(mut report) = serde_json::from_str::<crate::contract::Reply>(&value)
                        else {
                            return false;
                        };
                        let text = std::mem::take(&mut report.text);
                        if report.status == 2 && !valid_translation(&text) {
                            report.status = 12;
                        }
                        crate::online::observe(id, &report);
                        self.report = Some(report);
                        text
                    } else {
                        value
                    };
                    let ok = self.accept(&key, &value);
                    if !ok {
                        if self.remote.is_some() && self.retry_at.is_none() {
                            self.retry_at = Some(Instant::now() + Duration::from_secs(60));
                        }
                        self.failed.insert(key.clone());
                    }
                    let result = if ok { value } else { key.clone() };
                    self.revision = self.revision.wrapping_add(1);
                    for old in self.cache.insert(key, result) {
                        self.evict(&old);
                    }
                }
            }
            Err(mpsc::TryRecvError::Disconnected) if self.hub_owner => {
                self.ready = true;
                self.local_unavailable = true;
                return true;
            }
            Err(mpsc::TryRecvError::Disconnected) => return false,
            _ => {}
        }
        if !self.ready {
            return self.started.elapsed()
                < Duration::from_secs(if self.shared { 7200 } else { 180 });
        }
        self.pending.is_none()
            || self.started.elapsed()
                < Duration::from_secs(if self.remote.is_some() { 26 } else { 4 })
    }
    // Segmentation evidence belongs to the source that observed it.
    // Retain the first segmentation only while its aligned key is resident.
    pub fn plan_boundary(&mut self, source: u8, doc: &samp_text::Document) -> Option<usize> {
        let proposed = self.structure.observe(source, doc);
        let text = doc.text();
        // The aligned key drops outer whitespace. Never retain a boundary
        // that cannot be recovered from that exact key on cache eviction.
        // A protected document may have the same visible text as plain prose.
        if self.shared
            || self.remote.is_some()
            || text.len() > 1024
            || text.trim() != text
            || !matches!(doc.spans().next(), Some((samp_text::Kind::Text, v)) if v == text)
        {
            return None;
        }
        if self.cache.contains_key(text)
            || self.pending.as_deref() == Some(text)
            || self.llm.as_ref().is_some_and(|queue| queue.contains(text))
        {
            return None;
        }
        if let Some(&(owner, i)) = self.boundaries.get(text) {
            if owner != source {
                return None;
            }
            if text
                .split_at_checked(i)
                .is_some_and(|(a, b)| !a.is_empty() && b.starts_with(char::is_whitespace))
            {
                return Some(i);
            }
            self.boundaries.remove(text);
            return None;
        }
        let i = proposed?;
        if self.boundaries.len() >= 1024 || !self.available() {
            return None;
        }
        let (a, b) = text.split_at_checked(i)?;
        if !a.chars().any(char::is_alphabetic) || !b.chars().any(char::is_alphabetic) {
            return None;
        }
        self.boundaries.insert(text.to_owned(), (source, i));
        Some(i)
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.llm.as_ref().is_some_and(batch::Queue::busy)
    }
    pub fn available(&self) -> bool {
        self.ready && self.pending.is_none()
    }
    pub fn request(&mut self, key: &str) {
        self.enqueue(key, false)
    }
    pub fn draft(&mut self, key: &str) -> Option<String> {
        self.enqueue(key, true);
        if self.obsolete || self.pending.as_deref() != Some(key) {
            return None;
        }
        let state = self.preview.try_lock().ok()?;
        state
            .as_ref()
            .filter(|(source, _)| source == key)
            .map(|(_, value)| value.clone())
    }
    fn evict(&mut self, old: &str) {
        if let Some((a, b)) = old
            .strip_prefix(crate::alignment::ALIGNED)
            .and_then(|k| k.split_once('\x1f'))
        {
            let full = format!("{a}{b}");
            if self
                .boundaries
                .get(&full)
                .is_some_and(|&(_, i)| i == a.len())
            {
                self.boundaries.remove(&full);
            }
        }
        self.cache.remove(old);
        self.failed.remove(old);
    }

    fn enqueue(&mut self, key: &str, live: bool) {
        if !self.available() || self.cache.contains_key(key) {
            return;
        }
        if self.cache.items.contains_key(key) {
            self.evict(key);
        }
        if self.llm.is_some() {
            self.enqueue_llm(key, live);
            return;
        }
        let mut message = key.to_owned();
        // The worker can score an existing final answer without decoding it
        // again. Tabs cannot occur in a validated answer or a styled phrase.
        if self.shared
            && let Some(fields) = key.strip_prefix(crate::alignment::ALIGNED)
        {
            let plain = fields.replace('\x1f', "");
            if !self.failed.contains(&plain)
                && let Some(target) = self.cache.get(&plain)
            {
                message.push('\t');
                message.push_str(target);
            }
        }
        if self.tx.try_send((message, live, self.reverse)).is_ok() {
            self.pending = Some(key.to_owned());
            self.started = Instant::now();
        }
    }
}

#[cfg(test)]
pub(crate) static MODEL_FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn ready_service(
        shared: bool,
    ) -> (
        Service,
        Receiver<(String, bool, bool)>,
        mpsc::Sender<String>,
    ) {
        let (tx, requests) = mpsc::sync_channel(4);
        let (replies, rx) = mpsc::channel();
        let service = Service {
            llm: None,
            hub_owner: false,
            local_unavailable: false,
            path_errors: Default::default(),
            paths: Default::default(),
            selected: 0,
            local_fallback: false,
            shared,
            remote: None,
            report: None,
            retry_at: None,
            reverse: false,
            beam_search: false,
            progress: Arc::new(AtomicU32::new(0)),
            tx,
            preview: Arc::new(std::sync::Mutex::new(None)),
            rx,
            _job: Arc::new(Job::new().unwrap()),
            ready: true,
            failed: Default::default(),
            cache: Default::default(),
            history: Default::default(),
            revision: 0,
            structure: Default::default(),
            boundaries: Default::default(),
            pending: None,
            obsolete: false,
            started: Instant::now(),
        };
        (service, requests, replies)
    }

    #[test]
    fn gpu_styles_share_only_the_exact_final_pair() {
        let (mut service, requests, replies) = ready_service(true);
        let first = "\x1eОдин \x1fдва три";
        service.request(first);
        assert_eq!(requests.try_recv().unwrap(), (first.into(), false, false));
        replies.send("1:Two three \x1f0:one.".into()).unwrap();
        assert!(service.poll());
        let plain = "Один два три";
        service.request(plain);
        assert_eq!(service.cache[plain], "Two three one.");
        assert!(requests.try_recv().is_err());
        let second = "\x1eОдин два \x1fтри";
        service.request(second);
        assert_eq!(
            requests.try_recv().unwrap(),
            (format!("{second}\tTwo three one."), false, false)
        );
        replies.send("1:Three \x1f0:two one.".into()).unwrap();
        assert!(service.poll() && service.failed.contains(second));
        assert_eq!(service.cache[plain], "Two three one.");
        service.reset_decoder();
        service.request(first);
        assert_eq!(requests.try_recv().unwrap().0, first);
        replies.send("32:One two three.".into()).unwrap();
        assert!(service.poll() && !service.failed.contains(first));
        assert_eq!(service.cache[plain], "One two three.");
    }

    #[test]
    fn exact_answer_is_shared_by_surfaces_while_another_query_is_busy() {
        let (mut service, requests, replies) = ready_service(false);
        let document =
            samp_text::Document::new("Добрый день.".as_bytes(), samp_text::Page::Utf8, &[])
                .unwrap();
        assert!(matches!(
            crate::pipeline::render(&document, &mut service, 1, false),
            crate::pipeline::Output::Pending
        ));
        assert!(requests.try_recv().is_ok());
        replies.send("Good afternoon.".to_owned()).unwrap();
        assert!(service.poll());
        service.pending = Some("A different request".into());
        for source in 1..=8 {
            let answer = crate::pipeline::render(&document, &mut service, source, false);
            let crate::pipeline::Output::Final(parts) = answer else {
                panic!("Cached answer missing for source {source}")
            };
            assert_eq!(
                parts.into_iter().map(|part| part.text).collect::<String>(),
                "Good afternoon."
            );
        }
        assert!(requests.try_recv().is_err());
    }

    fn cell(n: usize) -> String {
        let letter =
            |i: usize| char::from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"[i % 52]);
        format!("{}{}", letter(n / 52), letter(n))
    }

    #[test]
    fn chat_history_does_not_resubmit_evicted_fragments() {
        use crate::{client::Row, view::decoded};
        use samp_text::{Document, Page};
        let (mut service, requests, replies) = ready_service(false);
        // A refresh visits all 100 rows after every reply. Eleven different
        // cells per row exceed the fragment LRU even with very short answers.
        let rows: Vec<_> = (0..100)
            .map(|slot| {
                let body = (0..11)
                    .map(|col| cell(slot as usize * 11 + col))
                    .collect::<Vec<_>>()
                    .join("|");
                let doc = Document::new(body.as_bytes(), Page::Utf8, &[]).unwrap();
                let row = Row {
                    slot,
                    stamp: 1,
                    prefix: vec![],
                    prefix_color: 0,
                    body: body.into_bytes(),
                    color: 0xffffff,
                };
                (row, doc)
            })
            .collect();
        let mut seen = std::collections::HashSet::new();
        loop {
            let mut completed = 0;
            for (row, doc) in rows.iter().rev() {
                let line = decoded(row, doc, Some(&mut service));
                if line.0.iter().filter(|(_, s)| s == "Translated").count() == 11 {
                    completed += 1;
                }
            }
            let Ok((key, _, _)) = requests.try_recv() else {
                assert_eq!(completed, rows.len());
                break;
            };
            assert!(
                seen.insert(key),
                "duplicate request after {} unique keys",
                seen.len()
            );
            replies.send("Translated".into()).unwrap();
            assert!(service.poll());
        }
        assert_eq!(seen.len(), 1100);
        assert!(service.cache.len() <= ANSWER_COUNT);
        let (row, doc) = &rows[99];
        let mut changed = row.clone();
        changed.color = 0xff00ff;
        changed.prefix = b"New".to_vec();
        let line = decoded(&changed, doc, Some(&mut service));
        assert_eq!(line.0[0].1, "New");
        assert_eq!(line.0[2], (changed.color, "Translated".into()));
        assert!(requests.try_recv().is_err());
        let protected = Document::new(rows[0].1.raw(), Page::Utf8, &["AA"]).unwrap();
        let line = decoded(&rows[0].0, &protected, Some(&mut service));
        assert_eq!(line.0[0].1, "AA");
        assert!(requests.try_recv().is_err());
        service.reset_decoder();
        assert_eq!(
            decoded(row, doc, Some(&mut service)),
            decoded(row, doc, None)
        );
        assert!(requests.try_recv().is_ok());
    }

    #[test]
    fn oversized_table_cannot_cycle_through_the_fragment_cache() {
        use crate::pipeline::{Output, render};
        use samp_text::{Document, Page};
        let (mut service, requests, _) = ready_service(false);
        let mut table = (0..=ANSWER_COUNT).map(cell).collect::<Vec<_>>();
        let doc = Document::new(table.join("|").as_bytes(), Page::Utf8, &[]).unwrap();
        assert!(matches!(
            render(&doc, &mut service, 2, false),
            Output::Failed
        ));
        assert!(requests.try_recv().is_err());
        table[ANSWER_COUNT] = table[0].clone();
        let doc = Document::new(table.join("|").as_bytes(), Page::Utf8, &[]).unwrap();
        assert!(matches!(
            render(&doc, &mut service, 2, false),
            Output::Pending
        ));
        assert_eq!(requests.try_recv().unwrap().0, "AA");
    }

    #[test]
    fn answer_cache_bounds_bytes_and_keeps_recent_hits() {
        let mut answers = Answers::default();
        for index in 0..ANSWER_COUNT {
            answers.insert(format!("key-{index}"), "value".into());
        }
        assert_eq!(answers.get("key-0").map(String::as_str), Some("value"));
        let removed = answers.insert("new".into(), "value".into());
        assert_eq!(removed, vec!["key-1"]);
        assert!(answers.get("key-0").is_some());
        assert!(answers.items.len() <= ANSWER_COUNT);
        for index in 0..200 {
            answers.insert(format!("large-{index}"), "x".repeat(16384));
        }
        assert!(answers.bytes <= ANSWER_BYTES);
        assert!(answers.items.len() < ANSWER_COUNT);
        answers.insert("oversized".into(), "x".repeat(ANSWER_BYTES + 1));
        assert!(answers.get("oversized").is_none());
        assert!(answers.bytes <= ANSWER_BYTES);
    }

    #[test]
    fn cleanup_preserves_current_busy_and_unverified_files() {
        let root = std::env::temp_dir().join(format!("samp-clean-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let worker = |bytes: &[u8]| {
            let hash = format!("{:x}", Sha256::digest(bytes));
            let path = root.join(format!("runtime-{}.exe", &hash[..16]));
            fs::write(&path, bytes).unwrap();
            path
        };
        let current = worker(b"MZcurrent");
        let old = worker(b"MZold");
        let busy = worker(b"MZbusy");
        let unrelated = worker(b"data");
        let damaged = worker(b"MZother");
        fs::write(&damaged, b"MZchanged").unwrap();
        let lock = fs::File::open(&busy).unwrap();
        cleanup_workers(&root, &current);
        assert!(!old.exists());
        assert!(busy.exists());
        drop(lock);
        cleanup_workers(&root, &current);
        assert!(!busy.exists());
        for path in [current, unrelated, damaged] {
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn interrupted_worker_extraction() {
        let root = std::env::temp_dir().join(format!(
            "samp-unpack-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(BIN, 8 << 20).unwrap();
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let path = root.join(format!("runtime-{}.exe", &hash[..16]));
        let stale = path.with_extension(format!("{}.0.tmp", std::process::id()));
        fs::write(&stale, b"stale").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| assert_eq!(unpack(&root).as_ref(), Some(&path)));
            }
        });
        assert_eq!(fs::read(&stale).unwrap(), b"stale");
        let modified = path.metadata().unwrap().modified().unwrap();
        assert_eq!(unpack(&root).as_ref(), Some(&path));
        assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
        fs::write(&path, b"damaged").unwrap();
        assert_eq!(unpack(&root).as_ref(), Some(&path));
        assert!(fs::read(&path).unwrap() == bytes);
        assert!(unpack(&path).is_none());
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert!(unpack(&root).is_none());
        fs::remove_dir(&path).unwrap();
        fs::remove_file(stale).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    fn lexical_digits_do_not_authorize_unrelated_numbers() {
        for value in ["12월", "오늘 12월.", "3D"] {
            assert!(valid_translation(value));
        }
        for value in [
            "",
            "  ",
            "broken\nresponse",
            "12월 500",
            "500$",
            "pay 100",
            "{FFFFFF}12월",
            "/pay",
            "12월\t",
        ] {
            assert!(!valid_translation(value));
        }
    }
    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn notification_colors() {
        use crate::{client::Row, view::line};
        use samp_text::Page;
        let _models = MODEL_FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut s = Service::installed(root, "ru-en").unwrap();
        let original = include_str!("../../samp-text/tests/fixtures/notification.utf8");
        for (page, blue, gold) in [
            (Page::Utf8, 0x0088ff, 0xffcc66),
            (Page::Cp1251, 0x5511cc, 0x22bb33),
        ] {
            let input = original
                .replace("{0088FF}", &format!("{{{blue:06X}}}"))
                .replace("{0088ff}", &format!("{{{blue:06x}}}"))
                .replace("{ffcc66}", &format!("{{{gold:06x}}}"));
            let row = Row {
                body: page.encode_display(&input, 144).unwrap(),
                prefix: vec![],
                color: 0xaaaaaa,
                prefix_color: 0,
                stamp: 1,
                slot: 0,
            };
            let before = s.revision;
            let start = Instant::now();
            let parts = loop {
                assert!(s.poll() && start.elapsed().as_secs() < 10);
                let parts = line(&row, page, &[], Some(&mut s)).0;
                if parts.iter().any(|(_, v)| v.contains("unread")) {
                    break parts;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            println!("notification {parts:x?}");
            assert_eq!(
                parts.iter().map(|(_, v)| v.as_str()).collect::<String>(),
                "You have 2 unread notifications [ Y >> SMS ]"
            );
            for (color, part) in &parts {
                if part.trim().is_empty() {
                    continue;
                }
                let expected = if part.contains("You have") || part.contains("unread") {
                    blue
                } else {
                    gold
                };
                assert_eq!(*color, expected, "{part}");
            }
            if page == Page::Cp1251 {
                assert_eq!(s.revision, before);
            }
        }
    }
    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn offline_routes_and_exit() {
        let _models = MODEL_FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        for (pair, text) in [
            ("en-ru", "Where is the airport?"),
            ("ro-en", "Unde este aeroportul?"),
            ("en-ro", "Where is the airport?"),
            ("pt-en", "Onde fica o aeroporto?"),
            ("en-pt", "Where is the airport?"),
            ("ru-en", "Где можно арендовать машину?"),
            ("en-ko", "Where is the airport?"),
            ("ru-ko", "Где аэропорт?"),
            ("uk-ru", "Де можна орендувати машину?"),
            ("ru-uk", "Где находится вокзал?"),
            ("ko-en", "공항에서 만나요"),
            ("ko-ru", "공항에서 만나요"),
        ] {
            let mut s = Service::launch(root.clone(), pair, false).unwrap();
            for _ in 0..18000 {
                assert!(s.poll(), "{pair}");
                s.request(text);
                if s.cache.contains_key(text) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let out = &s.cache[text];
            println!("{pair} {out}");
            assert_ne!(out, text);
            assert!(out.to_lowercase().contains(match pair {
                "ro-en" | "pt-en" => "airport",
                "en-pt" => "aeroporto",
                "en-ro" => "aeroport",
                "ru-en" => "car",
                "en-ko" | "ru-ko" => "공항",
                "uk-ru" => "аренд",
                "ru-uk" => "станц",
                "ko-en" => "airport",
                _ => "аэропорт",
            }));
            if pair == "ru-en" {
                use crate::{client::Row, pipeline::render, view::line};
                use samp_text::{Document, Page};
                let render = |text: &str, s: &mut Service| {
                    let doc = Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
                    for _ in 0..500 {
                        assert!(s.poll());
                        if let Some(result) = render(&doc, s, 2, false).tagged(0xffffff) {
                            return result;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    panic!("timeout");
                };
                for (input, expected) in [
                    ("Я {FF0000}не{FFFFFF} согласен", "disagree"),
                    ("Я {FF0000}с тобой{FFFFFF} согласен", "with you"),
                ] {
                    let doc = Document::new(input.as_bytes(), Page::Utf8, &[]).unwrap();
                    let mut highlight = String::new();
                    for _ in 0..500 {
                        assert!(s.poll());
                        if let crate::pipeline::Output::Final(runs) =
                            crate::pipeline::render(&doc, &mut s, 1, false)
                        {
                            highlight = runs
                                .iter()
                                .filter(|p| p.color == Some(0xff0000))
                                .map(|p| p.text.as_str())
                                .collect();
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    assert_eq!(highlight.trim(), expected);
                    let revision = s.revision;
                    let result = render(input, &mut s);
                    assert!(result.contains("{FF0000}") && result.contains(expected));
                    let table = render(&format!("{input}\t\t99$\r\n{input}"), &mut s);
                    assert!(table.contains("\t\t99$\r\n"));
                    assert_eq!(table.matches(expected).count(), 2);
                    assert_eq!(revision, s.revision);
                }
                let first = render("{FF0000}До старта 00:45\t$125\nСчёт 1:1", &mut s);
                let before = s.revision;
                let second = render("{FF0000}До старта 00:44\t$9999\nСчёт 1:2", &mut s);
                assert!(first.contains("00:45\t$125\n"));
                assert!(
                    second.starts_with("{FF0000}")
                        && second.contains("00:44\t$9999\n")
                        && second.ends_with("1:2")
                );
                assert_eq!(before, s.revision);
                for tick in (0..60).rev() {
                    let timer = format!("{{FF0000}}До старта 00:{tick:02}");
                    assert!(render(&timer, &mut s).ends_with(&format!("00:{tick:02}")));
                }
                assert_eq!(before, s.revision, "timer fragments must be warm");
                let table = "Услуга\t\tЦена\r\nТакси\t\t{AA1100}99$";
                let menu = render(table, &mut s);
                let before = s.revision;
                assert_eq!(render(table, &mut s), menu);
                let changed = render("Услуга\t\tЦена\r\nТакси\t\t{AA1100}100$", &mut s);
                assert!(changed.ends_with("\t\t{AA1100}100$"));
                assert_eq!(s.revision, before);
                let plain = "Поступило новое сообщение";
                let padded = format!("{plain} ");
                let make = |text: &str| Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
                for tail in ["письмо", "уведомление", "сообщение"] {
                    s.structure
                        .observe(2, &make(&format!("Поступило новое {tail}")));
                }
                assert_eq!(s.plan_boundary(2, &make(&padded)), None);
                assert!(!s.boundaries.contains_key(&padded));
                let offset = "Поступило новое".len();
                s.boundaries.insert(plain.to_owned(), (2, offset));
                assert_eq!(s.plan_boundary(1, &make(plain)), None);
                assert_eq!(s.plan_boundary(2, &make(plain)), Some(offset));
                // A stale offset in a multibyte character must not reach
                // the worker. The full sentence remains translatable.
                s.boundaries.insert(plain.to_owned(), (2, 1));
                assert_eq!(s.plan_boundary(2, &make(plain)), None);
                assert!(!s.boundaries.contains_key(plain));
                let answer = render(plain, &mut s);
                assert_ne!(answer, plain);
                assert_eq!(render(plain, &mut s), answer);
                let skills = include_str!("../../samp-text/tests/fixtures/skills.utf8");
                let table = render(skills, &mut s);
                let before = s.revision;
                assert_eq!(render(skills, &mut s), table);
                let columns = |text: &str| {
                    Document::new(text.as_bytes(), Page::Utf8, &[])
                        .unwrap()
                        .columns()
                };
                assert_eq!(columns(skills), columns(&table));
                let revised = skills.replace("3 [125]", "21 [100]");
                assert_eq!(render(&revised, &mut s).matches("21 [100]").count(), 4);
                assert_eq!(before, s.revision);
                let rp = "[Радио] Капитан John_Smith[152]: Всем собраться у участка!";
                let result = render(rp, &mut s);
                assert!(result.contains("John_Smith[152]"));
                let row = Row {
                    body: rp.as_bytes().to_vec(),
                    prefix: vec![],
                    color: 0xffffff,
                    stamp: 0,
                    prefix_color: 0,
                    slot: 0,
                };
                let before = s.revision;
                let chat: String = line(&row, Page::Utf8, &[], Some(&mut s))
                    .0
                    .into_iter()
                    .map(|(_, x)| x)
                    .collect();
                assert_eq!(chat, result);
                assert!(s.pending.is_none());
                assert_eq!(before, s.revision);
            }
            if pair == "ru-ko" {
                use crate::{client::Row, view::line};
                let row=Row{body:samp_text::Page::Cp1251.encode_display("{00BFFF}Привет, {FFFFFF}Desire_Messier! Сегодня {FFAA00}25 декабря 2026",255).unwrap(),prefix:vec![],color:0xffffff,stamp:0,prefix_color:0,slot:0};
                let mut runs = Vec::new();
                for _ in 0..400 {
                    assert!(s.poll());
                    runs = line(&row, samp_text::Page::Cp1251, &[], Some(&mut s)).0;
                    if s.pending.is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                let display: String = runs.iter().map(|(_, x)| x.as_str()).collect();
                println!("R3 KO {display}");
                assert!(display.contains("Desire_Messier") && display.contains("오늘"));
                let date: String = runs
                    .iter()
                    .filter(|(color, _)| *color == 0xffaa00)
                    .map(|(_, x)| x.as_str())
                    .collect();
                assert_eq!(date, "25 12월 2026");
                assert!(!display.chars().any(|c| ('А'..='я').contains(&c)));
            }
            if pair == "en-ru" {
                for (n, form) in [(1, "билет"), (2, "билета"), (5, "билетов"), (21, "билет")]
                {
                    let source = format!("I need {n} tickets");
                    let doc =
                        samp_text::Document::new(source.as_bytes(), samp_text::Page::Utf8, &[])
                            .unwrap();
                    let before = s.revision;
                    let start = Instant::now();
                    let result = loop {
                        assert!(s.poll() && start.elapsed().as_secs() < 8);
                        if let Some(value) =
                            crate::pipeline::render(&doc, &mut s, 1, false).tagged(0)
                        {
                            break value;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    };
                    assert!(result.ends_with(&format!("{n} {form}")), "{result}");
                    let highlighted = format!("{{FF0000}}I need {{00FF00}}{n}{{0000FF}} tickets");
                    let styled = samp_text::Document::new(
                        highlighted.as_bytes(),
                        samp_text::Page::Utf8,
                        &[],
                    )
                    .unwrap();
                    let output = crate::pipeline::render(&styled, &mut s, 2, false)
                        .tagged(0)
                        .unwrap();
                    assert!(
                        output.contains(&format!("{{00FF00}} {n}{{0000FF}}")),
                        "{output}"
                    );
                    let draft = crate::pipeline::render(&doc, &mut s, 0, true);
                    assert_eq!(draft.tagged(0).unwrap(), result);
                    let crate::pipeline::Output::Final(parts) = draft else {
                        panic!("missing final draft")
                    };
                    assert_eq!(
                        parts
                            .iter()
                            .filter(|p| p.kind == samp_text::Kind::Number)
                            .count(),
                        1
                    );
                    assert_eq!(s.revision, before + 1);
                }
                for source in ["Where are you?", "- Where are you?"] {
                    for _ in 0..400 {
                        assert!(s.poll());
                        s.request(source);
                        if s.cache.contains_key(source) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let out = &s.cache[source];
                    assert!(out.contains("ты"));
                    assert_eq!(out.starts_with(['-', '–', '—']), source.starts_with('-'));
                    println!("{source} => {out}");
                }
            }
            if pair == "ru-en" {
                use crate::{client::Row, view::line};
                let row=Row{body:"{EF9800}Обучение: {FFFFFF}нажмите Y, откройте телефон и выберите Контакты >> Макс >> Позвонить. Desire_Messier! Сегодня 25 декабря 2026 /donate {FFAA00}[ Y >> Квесты ]".as_bytes().to_vec(),prefix:vec![],color:0xffffff,stamp:0,prefix_color:0,slot:0};
                let mut out = String::new();
                for _ in 0..400 {
                    assert!(s.poll());
                    out = line(&row, samp_text::Page::Utf8, &[], Some(&mut s))
                        .0
                        .into_iter()
                        .map(|(_, x)| x)
                        .collect();
                    if s.pending.is_none() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                println!("R3 sample {out}");
                assert!(
                    out.contains("Desire_Messier")
                        && out.contains("[ Y >> Quests ]")
                        && out.contains("/donate")
                        && !out.chars().any(|c| ('А'..='я').contains(&c))
                );
            }
            if pair == "en-ru" {
                let key = "Can we meet near the station?";
                s.request(key);
                assert!(s.pending.is_some());
                s.reset_decoder();
                assert!(s.draft(key).is_none());
                let start = Instant::now();
                while !s.available() {
                    assert!(s.poll() && start.elapsed().as_secs() < 10);
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(s.cache.is_empty() && s.failed.is_empty());
            }
            drop(s);
        }
    }
}
