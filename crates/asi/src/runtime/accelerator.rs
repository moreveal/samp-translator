//! Optional model lifecycle. Only the session thread owns services and selects routes.
use crate::{
    service::{Retry, Service},
    surfaces::Reverse,
    view::MODES,
};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Instant,
};
static ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
static GPU_CHECK: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
extern "C" fn gpu_status(retry: bool) -> u32 {
    let Some(root) = ROOT.get() else { return 0 };
    let state = GPU_CHECK.load(Relaxed);
    if state == 0 || (retry && state >= 3) {
        if GPU_CHECK
            .compare_exchange(state, 1, Relaxed, Relaxed)
            .is_ok()
        {
            let task = std::thread::Builder::new()
                .name("gpu-check".into())
                .spawn(move || {
                    let result = match crate::service::probe_gpu(root) {
                        Some(true) => 2,
                        Some(false) => 3,
                        None => 4,
                    };
                    GPU_CHECK.store(result, Relaxed);
                });
            if task.is_err() {
                GPU_CHECK.store(4, Relaxed);
            }
        }
    }
    GPU_CHECK.load(Relaxed)
}

fn download_command(dir: &Path) -> Option<String> {
    let path = dir.to_str()?;
    if !dir.is_absolute() || path.chars().any(char::is_control) {
        return None;
    }
    // PowerShell recognizes typographic single quotes as string delimiters too.
    let path = path
        .replace('\'', "''")
        .replace('‘', "' + [char]8216 + '")
        .replace('’', "' + [char]8217 + '")
        .replace('‚', "' + [char]8218 + '")
        .replace('‛', "' + [char]8219 + '");
    let mut files = Vec::new();
    for line in include_str!("../../../worker/gpu/files.txt").lines() {
        let mut fields = line.split_whitespace();
        let name = fields.next()?;
        let _bytes = fields.next()?;
        let hash = fields.next()?;
        let url = fields.next()?;
        if url.starts_with("https://") {
            files.push(format!("'{} {} {}'", name, hash, url));
        }
    }
    let script = include_str!("gpu-download.ps1")
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ")
        .replace("{{files}}", &files.join(","))
        .replace("{{directory}}", &path);
    Some(script)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn gpu_command(out: *mut u8, cap: usize) -> bool {
    let Some(root) = ROOT.get() else { return false };
    let dir = crate::service::models(root).join("madlad-v1");
    let Some(command) = download_command(&dir) else {
        return false;
    };
    if out.is_null() || command.len() >= cap {
        return false;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(command.as_ptr(), out, command.len());
        *out.add(command.len()) = 0;
    }
    true
}

static ACTION: AtomicU32 = AtomicU32::new(0);
static VIEW: Mutex<[u32; 7]> = Mutex::new([0; 7]);
#[unsafe(no_mangle)]
pub extern "C" fn model_action(action: u32) {
    ACTION.store(action, Relaxed);
}
#[unsafe(no_mangle)]
unsafe extern "C" fn model_info(out: *mut u32) {
    let snapshot = VIEW.lock().map(|s| *s).unwrap_or_default();
    unsafe { std::ptr::copy_nonoverlapping(snapshot.as_ptr(), out, 7) }
}
#[derive(Default)]
pub struct Meter {
    phase: AtomicU32,
    done: AtomicU32,
    total: AtomicU32,
    pub latency: AtomicU32,
    speed: Mutex<Option<(Instant, u32, f64)>>,
}
impl Meter {
    pub fn update(&self, line: &str) {
        let mut parts = line.split_whitespace();
        let phase = match parts.next() {
            Some("BYTES") => {
                let mut num = || {
                    parts
                        .next()
                        .and_then(|v| v.parse::<u32>().ok())
                        .unwrap_or_default()
                };
                let (done, total) = (num(), num());
                self.done.store(done, Relaxed);
                self.total.store(total, Relaxed);
                if let Ok(mut state) = self.speed.lock() {
                    let (t, n, s) = state.get_or_insert((Instant::now(), done, 0.));
                    let dt = t.elapsed().as_secs_f64();
                    if dt > 1.0 {
                        let sample = done.saturating_sub(*n) as f64 / dt;
                        *s = if *s == 0. {
                            sample
                        } else {
                            *s * 0.7 + sample * 0.3
                        };
                        *n = done;
                        *t = Instant::now();
                    }
                }
                2
            }
            Some("VERIFY" | "WARM") => 3,
            Some("ERROR") => match parts.next() {
                Some("driver") => 6,
                Some("network") => 7,
                Some("space") => 8,
                Some("checksum") => 9,
                Some("missing") => 10,
                _ => 11,
            },
            _ => return,
        };
        self.phase.store(phase, Relaxed);
    }
}
pub struct Manager {
    pub pair: Option<(Service, Option<Reverse>)>,
    meter: Arc<Meter>,
    route: usize,
    requested: bool,
    retry: Retry,
    allow: bool,
    online: bool,
    remaining: u32,
}
fn remaining(root: &Path) -> u32 {
    let dir = crate::service::models(root).join("madlad-v1");
    let mut total = 0;
    let mut archive = 0;
    let mut unpack = false;
    for l in include_str!("../../../worker/gpu/files.txt").lines() {
        let mut fields = l.split_whitespace();
        let name = fields.next().unwrap();
        let size = fields.next().unwrap().parse::<u32>().unwrap();
        let have = dir
            .join(name)
            .metadata()
            .is_ok_and(|m| m.len() == size as u64);
        let bytes = if have {
            0
        } else {
            size.saturating_sub(
                dir.join(format!("{name}.part"))
                    .metadata()
                    .map_or(0, |m| m.len() as u32),
            )
        };
        if name.ends_with(".zip") {
            if unpack {
                total += archive
            }
            archive = bytes;
            unpack = false;
        } else if fields.nth(1).unwrap().starts_with('@') {
            unpack |= !have;
        } else {
            total += bytes;
        }
    }
    total + if unpack { archive } else { 0 }
}
impl Manager {
    pub fn new(root: &Path) -> Self {
        let _ = ROOT.set(root.to_owned());
        Self {
            pair: None,
            meter: Arc::default(),
            route: 0,
            requested: false,
            retry: Retry::default(),
            allow: false,
            online: false,
            remaining: 0,
        }
    }
    pub fn tick(&mut self, root: &Path, mode: usize, enabled: bool, demo: bool) -> bool {
        let action = ACTION.swap(0, Relaxed);
        let save = |s: &str| {
            if !demo && let Some(dir) = crate::preferences::dir() {
                let _ = crate::preferences::save(&dir.join("model"), s);
            }
        };
        if action != 0 || mode != self.route || !enabled {
            self.route = mode;
            self.retry = Retry::default();
            self.pair = None;
            self.online = false;
            if action != 0 {
                self.requested = action == 1 || action == 4;
                self.allow = action == 1;
                self.meter = Arc::default();
                if action == 2 {
                    self.meter.phase.store(5, Relaxed);
                }
                self.remaining = remaining(root);
                save(if self.allow { "install" } else { "fast" });
            }
        }
        let now = Instant::now();
        let attempt = self.requested && enabled && self.retry.due.is_none_or(|t| t <= now);
        if attempt && self.pair.is_none() {
            self.retry.due = None;
            self.online = false;
            self.meter = Arc::default();
            self.meter.phase.store(1, Relaxed);
            self.pair = Service::madlad(root.into(), MODES[mode].0, self.allow, self.meter.clone())
                .map(|(a, b)| (a, Some(Reverse::shared(b))));
        }
        if attempt {
            if let Some((forward, back)) = &mut self.pair
                && forward.poll()
                && back.is_some()
            {
                if self.online && forward.revision != 0 {
                    self.retry = Retry::default();
                }
                if forward.ready && !self.online {
                    self.online = true;
                    self.allow = false;
                    self.remaining = 0;
                    self.meter.phase.store(4, Relaxed);
                    save("madlad");
                }
            } else {
                // Keep CPU fallback live between attempts. Never retry an
                // installation or change the player's saved model on a crash.
                if self.online || self.retry.recovering() {
                    self.retry.schedule(now);
                } else {
                    self.requested = false;
                    save("fast");
                }
                self.online = false;
                self.pair = None;
                self.remaining = remaining(root);
                if self.meter.phase.load(Relaxed) < 6 {
                    self.meter.phase.store(11, Relaxed);
                }
            }
        }
        let m = &self.meter;
        let done = m.done.load(Relaxed);
        let total = m.total.load(Relaxed);
        let speed = m
            .speed
            .lock()
            .ok()
            .and_then(|v| v.map(|(_, _, s)| s as u32))
            .unwrap_or(0);
        let eta = total.saturating_sub(done).checked_div(speed).unwrap_or(0);
        let phase = if enabled { m.phase.load(Relaxed) } else { 0 };
        if let Ok(mut v) = VIEW.lock() {
            *v = [
                phase,
                done,
                total,
                eta,
                m.latency.load(Relaxed),
                self.remaining,
                speed,
            ];
        }
        self.online
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samp_text::{Document, Page};

    #[test]
    fn gpu_command_uses_the_manifest_and_quotes_the_model_path() {
        let cmd = download_command(Path::new(r"C:\Game's folder\madlad-v1")).unwrap();
        assert!(cmd.contains("Game''s folder"));
        assert_eq!(cmd.matches("https://").count(), 7);
        assert!(cmd.contains("Get-ModelDigest"));
        assert!(!cmd.contains("{{"));
        assert!(cmd.len() < 8192);
    }

    fn translated(service: &mut Service, doc: &Document) -> String {
        let start = Instant::now();
        loop {
            assert!(service.poll() && start.elapsed().as_secs() < 15);
            match crate::pipeline::render(doc, service, 1, false) {
                crate::pipeline::Output::Pending => {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                result => return result.tagged(0x123456).expect("missing GPU result"),
            }
        }
    }

    #[test]
    #[ignore = "explicit GPU hardware test"]
    fn bidirectional() {
        let Some(dir) = std::env::var_os("SAMP_GPU_TEST") else {
            return;
        };
        // Device changes invalidate the same global queue as the surface tests.
        let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(dir);
        let mut manager = Manager::new(&root);
        model_action(1);
        let start = Instant::now();
        while !manager.tick(&root, 2, true, true) {
            assert!(
                start.elapsed().as_secs() < 90 && manager.requested,
                "{:?}",
                *VIEW.lock().unwrap()
            );
            std::thread::sleep(std::time::Duration::from_millis(32));
        }
        let (a, b) = manager.pair.as_mut().unwrap();
        let b = b.as_mut().unwrap().inner();
        let src = "Где можно арендовать машину?";
        let dst = "Where are you?";
        a.request(src);
        b.draft(dst);
        while !a.cache.contains_key(src) || !b.cache.contains_key(dst) {
            assert!(a.poll() && b.poll());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        println!("MADLAD {} / {}", a.cache[src], b.cache[dst]);
        assert!(a.cache[src].contains("car") && b.cache[dst].contains("Где"));
        let doc = Document::new(
            "Где можно {FF0000}арендовать{FFFFFF} машину?".as_bytes(),
            Page::Utf8,
            &[],
        )
        .unwrap();
        let before = a.revision;
        let styled = translated(a, &doc);
        assert!(styled.contains("{FF0000}rent"));
        let plain = Document::new(styled.as_bytes(), Page::Utf8, &[]).unwrap();
        let visible: String = plain
            .spans()
            .filter_map(|(k, s)| (k == samp_text::Kind::Text).then_some(s))
            .collect();
        assert_eq!(visible, a.cache[src]);
        for id in [1, 2, 4, 8] {
            let translated = crate::pipeline::render(&doc, a, id, false).tagged(0x123456);
            assert_eq!(translated.as_ref(), Some(&styled));
        }
        assert_eq!(before + 1, a.revision);
        let mut chat = Vec::new();
        for (input, expected) in [
            (
                "{EF9800}Обучение: {FFFFFF}нажмите Y, откройте телефон и выберите Контакты",
                "{EF9800}Tutorial: {FFFFFF}Press Y, open the phone and select Contacts",
            ),
            (
                "{0099FF}Часы в Игре: {FFCC00}Сегодня: 0 | Всего: 17",
                "{0099FF}Hours in Game: {FFCC00}Today: 0 | Total: 17",
            ),
            (
                "Я {FF0000}не{FFFFFF} согласен.",
                "I {FF0000}disagree{FFFFFF}.",
            ),
            (
                "{FF0000}Выключи{FFFFFF} его.",
                "{FF0000}Turn {FFFFFF}it {FF0000}off{FFFFFF}.",
            ),
        ] {
            let bytes = Page::Cp1251.encode_display(input, 256).unwrap();
            let doc = Document::new(&bytes, Page::Cp1251, &[]).unwrap();
            let result = translated(a, &doc);
            println!("MADLAD {result}");
            assert_eq!(result, expected);
            assert_eq!(doc.raw(), bytes);
            chat.push(doc);
        }
        crate::native::check_gpu_chat(&chat, a);
        // A wide scoring batch must keep the cached final in the base color.
        // The next short request still has to work on this same device.
        let many = ["машина аптека больница мост склад банк"; 4].join(" ");
        let plain = Document::new(many.as_bytes(), Page::Utf8, &[]).unwrap();
        let final_text = translated(a, &plain);
        let marked = many.replacen(' ', " {00FF00}", 1);
        let wide = Document::new(marked.as_bytes(), Page::Utf8, &[]).unwrap();
        let before = a.revision;
        assert_eq!(translated(a, &wide), final_text);
        assert_eq!(a.revision, before + 1);
        assert!(a.failed.is_empty());
        let reverse = Document::new(b"I {FF0000}disagree{FFFFFF}.", Page::Utf8, &[]).unwrap();
        assert_eq!(translated(b, &reverse), "Я {FF0000}не согласен{FFFFFF}.");
        // Lose the reverse half of the shared process twice. CPU remains
        // selected during retry and a new pair must load from disk each time.
        for _ in 0..2 {
            manager.pair.as_mut().unwrap().1 = None;
            assert!(!manager.tick(&root, 2, true, true));
            assert!(manager.requested && !manager.allow && manager.retry.due.is_some());
            let start = Instant::now();
            while !manager.tick(&root, 2, true, true) {
                assert!(start.elapsed().as_secs() < 60 && manager.requested);
                std::thread::sleep(std::time::Duration::from_millis(32));
            }
        }
        let worker = &mut manager.pair.as_mut().unwrap().0;
        assert!(translated(worker, &doc).contains("rent"));
        model_action(3);
        assert!(!manager.tick(&root, 2, true, true));
        assert!(manager.pair.is_none());
    }
}
