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
fn unpack(root: &std::path::Path) -> Option<PathBuf> {
    static EXTRACTION: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = EXTRACTION.lock().ok()?;
    fs::create_dir_all(root).ok()?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(BIN, 8 << 20).ok()?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let path = root.join(format!("runtime-{}.exe", &hash[..16]));
    if !path.exists() {
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&temp).ok()?;
        file.write_all(&bytes).ok()?;
        drop(file);
        fs::rename(temp, &path).ok()?;
    }
    (fs::read(&path).ok()? == bytes).then_some(path)
}
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
// Source numbers never enter the model. A target word can include digits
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
pub struct Service {
    pub shared: bool,
    reverse: bool,
    pub beam_search: bool,
    progress: Arc<AtomicU32>,
    tx: SyncSender<(String, bool, bool)>,
    preview: Arc<std::sync::Mutex<Option<(String, String)>>>,
    rx: Receiver<String>,
    _job: std::sync::Arc<Job>,
    pub ready: bool,
    pub failed: std::collections::HashSet<String>,
    pub cache: std::collections::HashMap<String, String>,
    pub revision: u64,
    pub structure: crate::structure::Observer,
    order: std::collections::VecDeque<String>,
    pending: Option<String>,
    started: Instant,
}
impl Service {
    pub fn launch(root: PathBuf, pair: &'static str, beam_search: bool) -> Option<Self> {
        Self::spawn(root, pair, beam_search, None, false).map(|p| p.0)
    }
    pub fn installed(root: PathBuf, pair: &'static str) -> Option<Self> {
        Self::spawn(root, pair, false, None, true).map(|p| p.0)
    }
    pub fn madlad(
        root: PathBuf,
        pair: &'static str,
        allow: bool,
        stats: Arc<crate::accelerator::Meter>,
    ) -> Option<(Self, Self)> {
        let (a, b) = Self::spawn(root, pair, false, Some((allow, stats)), false)?;
        Some((a, b?))
    }
    fn spawn(
        root: PathBuf,
        pair: &'static str,
        beam_search: bool,
        gpu: Option<(bool, Arc<crate::accelerator::Meter>)>,
        offline: bool,
    ) -> Option<(Self, Option<Self>)> {
        let (src, dst) = pair.split_once('-')?;
        let shared = gpu.is_some();
        let progress = Arc::new(AtomicU32::new(0));
        let meter = progress.clone();
        let job = Arc::new(Job::new()?);
        let weak = Arc::downgrade(&job);
        let (tx, requests) = mpsc::sync_channel::<(String, bool, bool)>(2);
        let preview = Arc::new(std::sync::Mutex::new(None));
        let snapshots = preview.clone();
        let (results, rx) = mpsc::sync_channel(2);
        let (back, rx2) = mpsc::sync_channel(2);
        std::thread::Builder::new()
            .name("samp-translation".into())
            .spawn(move || -> Option<()> {
                let exe = unpack(&root)?;
                let bootstrap = weak.upgrade()?;
                let mut cmd = Command::new(exe);
                cmd.arg(root.join("models"));
                if let Some((allow, _)) = gpu.as_ref() {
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
                let mut child = cmd
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn()
                    .ok()?;
                if unsafe { AssignProcessToJobObject(bootstrap.0, child.as_raw_handle()) } == 0 {
                    let _ = child.kill();
                    return None;
                }
                drop(bootstrap);
                let mut input = child.stdin.take()?;
                let mut output = BufReader::new(child.stdout.take()?).lines();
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
                    } else if let Some(n) = line.strip_prefix("PROGRESS ") {
                        meter.store(1 + n.parse::<u32>().ok()?.min(99), Ordering::Relaxed);
                    } else {
                        return None;
                    }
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
                        write!(
                            input,
                            "{}\t{}\t",
                            if reverse { src } else { dst },
                            u8::from(live)
                        )
                        .ok()?;
                    } else if live {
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
        let make = |rx, reverse| Self {
            shared,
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
            revision: 0,
            structure: Default::default(),
            order: Default::default(),
            pending: None,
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
    pub fn poll(&mut self) -> bool {
        match self.rx.try_recv() {
            Ok(value) if !self.ready => {
                if value != "READY" {
                    return false;
                }
                self.ready = true;
            }
            Ok(value) => {
                if let Some(key) = self.pending.take() {
                    if self.cache.len() >= 1024
                        && let Some(old) = self.order.pop_front()
                    {
                        self.cache.remove(&old);
                        self.failed.remove(&old);
                    }
                    let ok = if key.starts_with(crate::alignment::ALIGNED) {
                        crate::alignment::validate(&key, &value)
                    } else {
                        valid_translation(&value)
                    };
                    if !ok {
                        self.failed.insert(key.clone());
                    }
                    let result = if ok { value } else { key.clone() };
                    self.order.push_back(key.clone());
                    self.revision = self.revision.wrapping_add(1);
                    self.cache.insert(key, result);
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => return false,
            _ => {}
        }
        if !self.ready {
            return self.started.elapsed()
                < Duration::from_secs(if self.shared { 7200 } else { 180 });
        }
        self.pending.is_none() || self.started.elapsed() < Duration::from_secs(4)
    }
    pub fn request(&mut self, key: &str) {
        self.enqueue(key, false)
    }
    pub fn draft(&mut self, key: &str) -> Option<String> {
        self.enqueue(key, true);
        if self.pending.as_deref() != Some(key) {
            return None;
        }
        let state = self.preview.try_lock().ok()?;
        state
            .as_ref()
            .filter(|(source, _)| source == key)
            .map(|(_, value)| value.clone())
    }
    fn enqueue(&mut self, key: &str, live: bool) {
        if self.ready
            && self.pending.is_none()
            && !self.cache.contains_key(key)
            && self
                .tx
                .try_send((key.to_owned(), live, self.reverse))
                .is_ok()
        {
            self.pending = Some(key.to_owned());
            self.started = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn offline_routes_and_exit() {
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        for (pair, text) in [
            ("en-ru", "Where is the airport?"),
            ("ro-en", "Unde este aeroportul?"),
            ("en-ro", "Where is the airport?"),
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
                "ro-en" => "airport",
                "en-ro" => "aeroport",
                "ru-en" => "car",
                "en-ko" | "ru-ko" => "공항",
                "uk-ru" => "аренд",
                "ru-uk" => "станц",
                "ko-en" => "airport",
                _ => "аэропорт",
            }));
            if pair == "ru-en" {
                use crate::{client::Row, surfaces::translate, view::line};
                use samp_text::{Document, Page};
                let render = |text: &str, s: &mut Service| {
                    let doc = Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
                    for _ in 0..500 {
                        assert!(s.poll());
                        if let Some(result) = translate(&doc, s, None) {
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
                        let runs =
                            crate::alignment::styled(&doc, &mut s).expect("alignment unavailable");
                        if !runs.is_empty() {
                            highlight = runs
                                .iter()
                                .filter(|(c, _)| *c == Some(0xff0000))
                                .map(|(_, v)| v.as_str())
                                .collect();
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    assert_eq!(highlight.trim(), expected);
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
            drop(s);
        }
    }
}
