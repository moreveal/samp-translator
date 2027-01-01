use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    System::{JobObjects::*, Threading::CREATE_NO_WINDOW},
};

#[path = "service/process.rs"]
mod process;
pub use process::prepare_launcher;
use process::{Job, cleanup_workers, launch_worker, unpack};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
// The local decoder validates bound integers separately. Online requests
// already exclude the original number spans and can return new digits.
pub(crate) fn valid_translation(value: &str) -> bool {
    if value.contains('/') || !crate::contract::valid_online_text("", value) {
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
#[path = "service/cache.rs"]
pub(crate) mod cache;
pub(crate) use cache::ANSWER_COUNT;
use cache::Answers;
#[cfg(test)]
use cache::ANSWER_BYTES;

#[path = "service/batch.rs"]
mod batch;
#[path = "service/local.rs"]
mod local;
#[path = "service/recovery.rs"]
mod recovery;
pub(crate) use recovery::Retry;

pub struct Service {
    pub(crate) languages: (&'static str, &'static str),
    pub(crate) memory_route: [u8; 32],
    pub(crate) memory_answer: String,
    local_tickets: std::collections::HashMap<String, crate::memory::Ticket>,
    llm: Option<batch::Queue>,
    cpu: Option<local::Local>,
    pub(crate) fresh: bool,
    pub(crate) field: Option<crate::contract::Field>,
    pub(crate) admitted: u64,
    pub hub_owner: bool,
    pub local_unavailable: bool,
    pub paths: std::collections::HashMap<u16, Box<Service>>,
    pub path_errors: std::collections::HashMap<u16, Instant>,
    pub selected: u16,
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
    job: Option<Arc<Job>>,
    watch: recovery::Watch,
    restart: Option<recovery::CpuRestart>,
    retry: Retry,
    pub ready: bool,
    pub failed: std::collections::HashSet<String>,
    pub cache: Answers,
    pub history: crate::view::History,
    pub revision: u64,
    pub structure: crate::structure::Observer,
    boundaries: std::collections::HashMap<String, (u16, usize)>,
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

// Match the exact CPU model legs verified by worker::cpu::open_backend. Ignore
// download mirrors and pack sizes. Only the active weights and vocabularies
// contribute to a route, including both legs of a translation via English.
fn cpu_revision(pair: &str, manifest: &str) -> Option<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let (src, dst) = pair.split_once('-')?;
    if src == dst {
        return None;
    }
    let mut hash = Sha256::new();
    let mut leg = |name: &str| {
        let mut count = 0;
        for line in manifest.lines() {
            let mut fields = line.split_whitespace();
            if fields.next() != Some(name) {
                continue;
            }
            let id = fields.nth(1)?;
            hash.update(id.as_bytes());
            count += 1;
        }
        matches!(count, 2 | 3).then_some(())
    };
    if src == "en" || dst == "en" {
        leg(pair)?;
    } else {
        leg(&format!("{src}-en"))?;
        leg(&format!("en-{dst}"))?;
    }
    Some(hash.finalize().into())
}

// Bump the relevant revision for changes to model inputs or decoder behavior.
// Neither the connection slot nor its credentials identify a translation model.
fn memory_fingerprint(
    pair: &str,
    _beam: bool,
    shared_gpu: bool,
    network: Option<&crate::contract::Route>,
) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(pair.as_bytes());
    hash.update([0]);
    if let Some(route) = network {
        let p = &route.profile;
        // A probe, routing owner or worker with an implicit fallback cannot
        // attest to a single provider. Explicit fallback has its own Service.
        if route.probe
            || route.catalog
            || route.cpu
            || route.fallback.is_some()
            || !matches!(p.id, 1..=14 | 16)
            || route.pair != pair
        {
            return [0; 32];
        }
    } else if !shared_gpu && cpu_revision(pair, include_str!("../../../worker/models.txt")).is_none() {
        return [0; 32];
    }
    // Query structure, language direction and actual context determine
    // compatibility. Provider credentials and model selection do not.
    hash.update(b"translation-contract-v3");
    hash.finalize().into()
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
        let memory_route = memory_fingerprint(pair, beam_search, shared, network.as_ref());
        let remote = network.as_ref().map(|n| n.profile.id);
        let mut llm = network.as_ref().and_then(batch::Queue::new);
        if let Some(queue) = &mut llm {
            queue.log = Some(root.join("startup.log"));
        }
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
        let steps = Arc::new(AtomicU32::new(0));
        let activity = steps.clone();
        let restart = (!shared && remote.is_none()).then(|| recovery::CpuRestart {
            root: root.clone(),
            pair,
        });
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
                if remote.is_none() {
                    cmd.env("SAMP_WORKER_PROGRESS", "1");
                }
                if network.is_some() {
                    cmd.arg("online");
                    if pipelined {
                        cmd.arg("batch");
                    }
                } else if let Some((allow, _)) = gpu.as_ref() {
                    cmd.arg("madlad")
                        .arg(if *allow { "install" } else { "offline" });
                } else {
                    cmd.arg(pair).arg(if offline && beam_search {
                        "offline-beam3"
                    } else if offline {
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
                let mut output = output.filter(|line| {
                    remote.is_some() || line.as_ref().map_or(true, |s| recovery::observe(&activity, s))
                });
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
                    if !shared && remote.is_none() && !live
                        && let Some(group) = msg.strip_prefix('\x1d')
                    {
                        for _ in serde_json::from_str::<(u64, Vec<String>)>(group).ok()?.1 {
                            results.send(output.next()?.ok()?).ok()?;
                        }
                        continue;
                    }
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
        let mut restart = restart;
        let mut make = |rx, reverse| Self {
            languages: if reverse { (dst, src) } else { (src, dst) },
            memory_route: if reverse {
                memory_fingerprint(&format!("{dst}-{src}"), false, true, None)
            } else {
                memory_route
            },
            memory_answer: String::new(),
            local_tickets: Default::default(),
            llm: llm.take(),
            cpu: (!shared && remote.is_none()).then(local::Local::default),
            fresh: false,
            field: None,
            admitted: 0,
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
            job: Some(job.clone()),
            watch: recovery::Watch::new(steps.clone()),
            restart: restart.take(),
            retry: Retry::default(),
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
    pub fn invalidate_paths(&mut self, mask: u16) {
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
        if let Some(cpu) = &mut self.cpu { cpu.reset(); }
        if let Some(queue) = &mut self.llm {
            queue.reset();
        }
        self.paths.clear();
        self.path_errors.clear();
        self.cache.clear();
        self.memory_answer.clear();
        self.local_tickets.clear();
        self.history = Default::default();
        self.boundaries.clear();
        self.failed.clear();
        self.structure = Default::default();
        self.obsolete = self.pending.is_some();
        if let Ok(mut snapshot) = self.preview.lock() {
            *snapshot = None;
        }
    }
    pub(crate) fn accept(&mut self, key: &str, value: &str) -> bool {
        if self.supports_runs() {
            return crate::alignment::validate_llm(key, value);
        }
        let Some(fields) = key.strip_prefix(crate::alignment::ALIGNED) else {
            return if self.remote.is_some() {
                crate::contract::valid_online_text(key, value)
            } else {
                valid_translation(value)
            };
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

        self.supervise(Instant::now(), |root, pair, beam| {
            Self::spawn(root, pair, beam, None, true, None).map(|p| p.0)
        })
    }

    fn poll_worker(&mut self) -> bool {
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
        loop {
            match self.rx.try_recv() {
                Ok(value) if !self.ready => {
                    if value != "READY" {
                        return false;
                    }
                    self.ready = true;
                    if self.retry.recovering() {
                        self.revision = self.revision.wrapping_add(1);
                    }
                }
                Ok(value) => {
                    if self.pending.is_some() {
                        let (key, value) = if let Some(cpu) = self.cpu.as_mut().filter(|c| c.grouped()) {
                            let Some((sequence, index, text)) = value.strip_prefix('\x1d')
                                .and_then(|line| serde_json::from_str::<(u64, usize, String)>(line).ok())
                                else { return false };
                            let Some(key) = cpu.take(sequence, index) else { return false };
                            if !cpu.grouped() { self.pending = None; }
                            (key, text)
                        } else {
                            (self.pending.take().unwrap(), value)
                        };
                        if self.pending.is_none() {
                            self.retry = Retry::default();
                        }
                        if self.obsolete {
                            self.obsolete = self.pending.is_some();
                            self.revision = self.revision.wrapping_add(1);
                            return true;
                        }
                        let value = if let Some(id) = self.remote {
                            let Ok(mut report) = serde_json::from_str::<crate::contract::Reply>(&value)
                            else {
                                return false;
                            };
                            let text = std::mem::take(&mut report.text);
                            if report.status == 2 && !crate::contract::valid_online_text(&key, &text) {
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
                        if let Some(ticket) = self.local_tickets.get(&key).copied() {
                            if ticket.stale() {
                                self.evict(&key);
                                self.revision=self.revision.wrapping_add(1);
                                return true;
                            }
                            if ok {ticket.record(&key,&value, false);}
                        }
                        let result = if ok { value } else { key.clone() };
                        self.revision = self.revision.wrapping_add(1);
                        for old in self.cache.insert(key, result) {
                            self.evict(&old);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) if self.hub_owner && !self.recoverable() => {
                    self.ready = true;
                    self.local_unavailable = true;
                    return true;
                }
                Err(mpsc::TryRecvError::Disconnected) => return false,
                _ => break,
            }
            if !self.cpu.as_ref().is_some_and(local::Local::grouped) { break; }
        }
        if !self.ready {
            return self.started.elapsed()
                < Duration::from_secs(if self.shared { 7200 } else { 180 });
        }
        self.start_wave();
        if self.pending.is_none() {
            true
        } else if self.remote.is_some() {
            self.started.elapsed() < Duration::from_secs(26)
        } else {
            !self.watch.stalled(Instant::now())
        }
    }
    // Segmentation evidence belongs to the source that observed it.
    // Retain the first segmentation only while its aligned key is resident.
    pub fn plan_boundary(&mut self, source: u16, doc: &samp_text::Document) -> Option<usize> {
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
            || self.cpu.as_ref().is_some_and(local::Local::waiting)
    }
    pub fn available(&self) -> bool {
        self.ready && self.pending.is_none()
    }
    pub(crate) fn supports_runs(&self) -> bool {
        self.llm.as_ref().is_some_and(batch::Queue::is_llm)
    }
    pub(crate) fn memory_llm(&self) -> bool {
        // The user-visible connection index can differ from the provider ID.
        self.supports_runs()
    }
    pub fn request(&mut self, key: &str) {
        let ticket = (|| {
            if !self.memory_llm() || !crate::contract::incoming_surface(self.selected) {
                return None;
            }
            // Direct prefetches lack the renderer's document frame. Bind the
            // original single-field input at admission too.
            let doc = samp_text::Document::new(key.as_bytes(), samp_text::Page::Utf8, &[]).ok()?;
            let _guard = crate::memory::frame(self.selected, &doc, self.field, false);
            crate::memory::ticket(&self.memory_route, true, self.field, key)
        })();
        self.request_scoped(key, ticket);
    }
    pub(crate) fn request_scoped(&mut self, key: &str, ticket: Option<crate::memory::Ticket>) {
        let before = self.admitted;
        self.enqueue(key, false);
        if self.admitted != before
            && let Some(t) = ticket
        {
            self.bind_memory(key, t);
        }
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
        self.local_tickets.remove(old);
        self.forget_memory(old);
        self.cache.remove(old);
        self.failed.remove(old);
    }

    fn enqueue(&mut self, key: &str, live: bool) {
        if !self.ready || self.cache.contains_key(key) {
            return;
        }
        if self.pending.is_some() {
            if !live && self.pending.as_deref() != Some(key)
                && let Some(cpu) = &mut self.cpu
                && cpu.enqueue(key, self.fresh)
            {
                self.admitted = self.admitted.wrapping_add(1);
            }
            return;
        }
        if self.cache.contains_slot(key) {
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
            self.admitted = self.admitted.wrapping_add(1);
            self.pending = Some(key.to_owned());
            self.started = Instant::now();
            self.watch.begin(self.started);
        }
    }
}

#[cfg(test)]
pub(crate) static MODEL_FIXTURE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
#[path = "service/tests.rs"]
pub(crate) mod tests;
