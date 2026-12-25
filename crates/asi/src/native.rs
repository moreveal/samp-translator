use super::*;
use minhook::MinHook;
use samp_text::Page;
use std::ffi::{CString, c_void};
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, Ordering};

static ACTION: AtomicU32 = AtomicU32::new(0);

#[unsafe(no_mangle)]
extern "C" fn apply_settings(page: i32, mode: i32, flags: u32) {
    if (0..PAGES.len() as i32).contains(&page) && (0..MODES.len() as i32).contains(&mode) {
        ACTION.store(
            1 + ((page as u32) << 8) + mode as u32 + ((flags & 1023) << 16),
            Ordering::Release,
        );
    }
}

fn unpack_action(action: u32) -> (usize, usize, u32) {
    let v = action - 1;
    (((v >> 8) & 255) as usize, (v & 255) as usize, v >> 16)
}

#[repr(C)]
struct Run {
    color: u32,
    text: *const u16,
    len: i32,
}
#[repr(C)]
struct Message {
    slot: u32,
    raw: *const u8,
    len: u32,
    original: *const i8,
    display: *const i8,
    spans: *const u32,
    runs: *const Run,
    count: u32,
}
unsafe extern "C" {
    fn st_profile(methods: *const usize, globals: *const usize);
    fn st_input(process: *mut c_void, read: *mut c_void, close: *mut c_void, cursor: *mut c_void);
    fn st_callback(index: u32) -> *mut c_void;
    fn st_bind(module: HMODULE, entry: *mut c_void, draw: *mut c_void, lost: *mut c_void);
    fn st_surfaces(a: *mut c_void, b: *mut c_void, c: *mut c_void, d: *mut c_void);
    fn st_publish(
        page: i32,
        mode: i32,
        status: i32,
        flags: u32,
        data: *const Message,
        count: u32,
        samples: *const *const i8,
    );
    fn st_check_editor() -> i32;
    fn st_demo(window: HWND, check: i32, image: *const u16) -> i32;
}

use crate::profiles::Profile;
const NAMES: [&str; 11] = [
    "chat.entry",
    "chat.draw",
    "fonts.lost",
    "labels",
    "bubbles",
    "dialogs",
    "fonts.small",
    "input.submit",
    "input.text",
    "dialog.confirm",
    "input.cursor",
];
static AVAILABLE: AtomicU32 = AtomicU32::new(815);
static CHAT_EVENTS: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
extern "C" fn chat_event(bit: u32) {
    CHAT_EVENTS.fetch_or(bit, Ordering::Relaxed);
}
static FRAME_SEEN: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
extern "C" fn translator_frame(width: u32, height: u32) {
    FRAME_SEEN.store((width << 16) | height, Ordering::Relaxed);
}

fn plan(mut ok: [bool; 11]) -> Result<([bool; 11], u32), &'static str> {
    if !ok[2] {
        return Err("fonts.lost unavailable");
    }
    if !ok[1] && !ok[10] {
        return Err("no frame callback");
    }
    // Keep chat entry and draw intact for late-loading row observers.
    ok[0] = false;
    ok[1] &= !ok[10];
    ok[10] = !ok[1];
    // Either frame callback can now arm the font observer independently.
    let mut features = 1 | 32;
    if ok[6] {
        if ok[3] {
            features |= 8;
        }
        if ok[4] {
            features |= 4;
        }
        if ok[5] {
            features |= 2;
        }
    } else {
        ok[5] = false;
        if ok[0] {
            ok[3] = false;
            ok[4] = false;
        }
    }
    ok[6] &= ok[3] || ok[4] || ok[5];
    ok[7] &= ok[8];
    ok[9] &= ok[8];
    // Existing submit owners keep their hooks. The window handles Enter in this case.
    if ok[8] {
        features |= 768;
    }
    Ok((ok, features))
}

pub unsafe fn install(module: HMODULE, root: &std::path::Path, profile: &Profile) -> bool {
    let mut log = format!(
        "SAMP Translator {} · {}\n",
        env!("CARGO_PKG_VERSION"),
        profile.id
    );
    let result = unsafe { connect(module, &mut log, profile) };
    match &result {
        Ok(flags) => {
            AVAILABLE.store(*flags, Ordering::Release);
            log += &format!("Active features: {flags:#x}\n");
        }
        Err(err) => log += &format!("Start failed: {err}\n"),
    }
    let _ = std::fs::write(root.join("startup.log"), log);
    result.is_ok()
}

unsafe fn connect(module: HMODULE, log: &mut String, profile: &Profile) -> Result<u32, String> {
    unsafe {
        st_profile(profile.methods.as_ptr(), profile.globals.as_ptr());
        let callbacks: [usize; 11] = profile.methods[..11].try_into().unwrap();
        let addresses = callbacks.map(|rva| (module as usize + rva) as *mut c_void);
        let mut originals = [null_mut(); 11];
        for (i, &addr) in addresses.iter().enumerate() {
            let name = NAMES[i];
            if matches!(std::ptr::read(addr.cast::<u8>()), 0xe9 | 0xeb | 0xcc | 0xff) {
                *log += &format!("{name}: already in use, skipped\n");
                continue;
            }
            match MinHook::create_hook(addr, st_callback(i as u32)) {
                Ok(orig) => originals[i] = orig,
                Err(err) => *log += &format!("{name}: {err:?}\n"),
            }
        }
        let mut owned = originals.map(|v| !v.is_null());
        let result = (|| -> Result<u32, String> {
            let (enabled, flags) = plan(owned)?;
            for i in 0..11 {
                if owned[i] && !enabled[i] {
                    MinHook::remove_hook(addresses[i])
                        .map_err(|e| format!("{} release: {e:?}", NAMES[i]))?;
                    originals[i] = null_mut();
                    owned[i] = false;
                }
            }
            *log += if enabled[0] {
                "chat path: entry\n"
            } else {
                "chat path: font observer\n"
            };
            st_surfaces(originals[3], originals[4], originals[5], originals[6]);
            st_bind(module, originals[0], originals[1], originals[2]);
            st_input(originals[7], originals[8], originals[9], originals[10]);
            for i in 0..11 {
                if enabled[i] {
                    MinHook::queue_enable_hook(addresses[i])
                        .map_err(|e| format!("{} enable: {e:?}", NAMES[i]))?;
                    *log += &format!("{}: queued\n", NAMES[i]);
                }
            }
            MinHook::apply_queued().map_err(|e| format!("activate: {e:?}"))?;
            Ok(flags)
        })();
        if result.is_err() {
            for i in 0..11 {
                if owned[i] {
                    let _ = MinHook::disable_hook(addresses[i]);
                    let _ = MinHook::remove_hook(addresses[i]);
                }
            }
        }
        result
    }
}

struct Prepared {
    slot: u32,
    raw: Vec<u8>,
    original: CString,
    display: CString,
    _text: Vec<Vec<u16>>,
    spans: Vec<u32>,
    runs: Vec<Run>,
}
fn plain(line: &Line) -> String {
    line.0.iter().map(|(_, x)| x.as_str()).collect()
}
fn prepare(
    mut row: client::Row,
    page: Page,
    names: &[&str],
    svc: Option<&mut Service>,
    demo: bool,
) -> Option<Prepared> {
    page.decode(&row.body).ok()?;
    if !demo {
        row.prefix.clear();
    }
    let source = line(&row, page, names, None);
    let spans = source
        .0
        .iter()
        .flat_map(|(color, text)| [*color, text.len() as u32])
        .chain([0, 0])
        .collect();
    let original = plain(&source);
    let translated = line(&row, page, names, svc);
    let display = plain(&translated);
    let text: Vec<Vec<_>> = translated
        .0
        .iter()
        .map(|(_, s)| s.encode_utf16().collect())
        .collect();
    let runs = text
        .iter()
        .zip(&translated.0)
        .map(|(s, (color, _))| Run {
            color: *color,
            text: s.as_ptr(),
            len: s.len() as i32,
        })
        .collect();
    Some(Prepared {
        slot: row.slot,
        raw: row.body,
        original: CString::new(original).ok()?,
        display: CString::new(display).ok()?,
        _text: text,
        spans,
        runs,
    })
}

pub fn session(source: impl ChatSource, root: PathBuf, hwnd: HWND, check: bool) -> Option<()> {
    let demo = !hwnd.is_null();
    let config = root.join(if demo {
        "test-settings.txt"
    } else {
        "settings.txt"
    });
    let saved = std::fs::read_to_string(&config).unwrap_or_default();
    let mut fields = saved
        .split_whitespace()
        .map(|x| x.parse::<usize>().unwrap_or_default());
    let mut page = fields.next().unwrap_or_default() % PAGES.len();
    let mut mode = fields.next().unwrap_or_default() % MODES.len();
    let mut flags = fields.next().unwrap_or(47) as u32 & 1023;
    let legacy = (page, mode, flags);
    let prefs = preferences::dir(&root);
    let mut connection = source.connection();
    if !demo {
        (page, mode, flags) = preferences::load(&prefs, connection.map(|x| x.1), legacy);
    }
    if demo && saved.is_empty() {
        page = 3;
    }
    if check {
        page = 3;
        mode = 1;
        flags = 47 | 64;
    }
    let available = AVAILABLE.load(Ordering::Acquire);
    let mut last_size = 0;
    let mut recorded = 0;
    let mut gpu = crate::accelerator::Manager::new(&root, demo);
    let mut gpu_active = false;
    let mut svc = None;
    let mut reverse = None;
    let mut start = true;
    let mut last = None;
    let mut previous = Vec::new();
    let mut router = language::Router::default();

    let _ = std::fs::write(
        root.join("status.txt"),
        if demo {
            "DX9 test"
        } else {
            "SA-MP · waiting for first frame · startup.log"
        },
    );
    let since = std::time::Instant::now();
    loop {
        if demo {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return Some(());
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if IsWindow(hwnd) == 0 {
                    return Some(());
                }
            }
        }
        let events = CHAT_EVENTS.load(Ordering::Relaxed);
        if !demo && events != recorded {
            use std::io::Write;
            if let Ok(mut log) = std::fs::OpenOptions::new()
                .append(true)
                .open(root.join("startup.log"))
            {
                for (i, label) in [
                    "font observer attached",
                    "chat font draw",
                    "row translated",
                    "original hovered",
                    "font device lost",
                    "chat refresh after display change",
                    "translated draw after display change",
                ]
                .iter()
                .enumerate()
                {
                    if (events & !recorded) & (1 << i) != 0 {
                        let _ = writeln!(log, "chat: {label}");
                    }
                }
            }
            recorded = events;
        }
        let size = FRAME_SEEN.load(Ordering::Relaxed);
        if !demo && size != 0 && size != last_size {
            use std::io::Write;
            last_size = size;
            if let Ok(mut log) = std::fs::OpenOptions::new()
                .append(true)
                .open(root.join("startup.log"))
            {
                let _ = writeln!(log, "DX9 back buffer {}x{}", size >> 16, size & 65535);
            }
            let _ = std::fs::write(
                root.join("status.txt"),
                format!(
                    "SA-MP · interface active · Ctrl + Alt + T · {}x{}",
                    size >> 16,
                    size & 65535
                ),
            );
        }
        let current = source.connection();
        if current != connection {
            connection = current;
            ACTION.store(0, Ordering::Release);
            (page, mode, flags) = preferences::load(&prefs, current.map(|x| x.1), legacy);
            previous.clear();
            svc = None;
            reverse = None;
            gpu.pair = None;
            crate::surfaces::configure(0);
            start = true;
        }
        let action = ACTION.swap(0, Ordering::AcqRel);
        if action > 0 {
            let old_mode = mode;

            (page, mode, flags) = unpack_action(action);
            if mode != old_mode {
                reverse = None;
                svc = None;
            }
            if demo {
                let _ = preferences::save(&config, &format!("{page} {mode} {flags}"));
            } else {
                preferences::store(&prefs, connection.map(|x| x.1), page, mode, flags);
            }
            start = true;
        }
        let effective = flags & (available | 0xd0);
        let active = mode != 0 && flags & 16 == 0;
        if start {
            router = language::Router::default();
            if !active {
                svc = None;
            }
            if !active || effective & 768 == 0 {
                reverse = None;
            }
            crate::surfaces::configure(if active { effective } else { 0 });
            if active && effective & 768 != 0 && reverse.is_none() {
                reverse = crate::surfaces::Reverse::start(&root, mode, false);
            }
            if active && svc.is_none() {
                svc = Service::launch(root.clone(), MODES[mode].0, false);
            }
            start = false;
            last = None;
        }
        if let Some(worker) = &mut svc
            && !worker.poll()
        {
            svc = None;
            let _ = std::fs::write(
                root.join("status.txt"),
                "Model download or worker failure. Retry in settings.",
            );
        }
        let use_gpu = gpu.tick(&root, mode, active, demo);
        if use_gpu != gpu_active {
            last = None;
            gpu_active = use_gpu;
            router = language::Router::default();
        }
        let (svc, reverse) = if let Some((forward, back)) = gpu.pair.as_mut().filter(|_| use_gpu) {
            (Some(forward), back)
        } else {
            (svc.as_mut(), &mut reverse)
        };
        let mut svc = svc;
        let status = match &svc {
            Some(s) if !s.ready => s.status(),
            Some(_) => reverse
                .as_ref()
                .map_or(0, |r| if r.status() == 0 { 0 } else { r.status() + 128 }),
            None if active => -1,
            _ => 0,
        };
        let codec = if demo { Page::Utf8 } else { PAGES[page].0 };
        crate::surfaces::tick(codec, mode, svc.as_deref_mut(), &root, reverse);
        let state = (
            page,
            mode,
            status,
            svc.as_ref().map_or(0, |s| s.revision),
            router.poll(),
        );
        let rows = source.rows(mode).unwrap_or_default();
        if last != Some(state) || previous != rows {
            let items: Vec<_> = rows
                .iter()
                .rev()
                .filter_map(|r| {
                    prepare(
                        r.clone(),
                        codec,
                        &[],
                        if effective & 1 != 0 && !demo && !r.prefix.is_empty() {
                            let doc = samp_text::Document::new(&r.body, codec, &[]).ok()?;
                            router.select(&root, mode, &doc, svc.as_deref_mut())
                        } else if effective & 1 != 0 {
                            svc.as_deref_mut()
                        } else {
                            None
                        },
                        demo,
                    )
                })
                .collect();
            let wire: Vec<_> = items
                .iter()
                .map(|i| Message {
                    slot: i.slot,
                    raw: i.raw.as_ptr(),
                    len: i.raw.len() as u32,
                    original: i.original.as_ptr(),
                    display: i.display.as_ptr(),
                    spans: i.spans.as_ptr(),
                    runs: i.runs.as_ptr(),
                    count: i.runs.len() as u32,
                })
                .collect();
            // Show one real non-ASCII line under each encoding in the menu.
            // Ambiguous bytes never silently change the server encoding.
            let sample = rows.iter().rev().find(|r| !r.body.is_ascii());
            let previews = PAGES.map(|(codec, _)| {
                let s = sample
                    .and_then(|r| codec.decode(&r.body).ok())
                    .unwrap_or_default();
                CString::new(s).unwrap_or_default()
            });
            let samples = previews.each_ref().map(|s| s.as_ptr());
            // The C++ consumer copies all strings before returning.
            unsafe {
                st_publish(
                    page as i32,
                    mode as i32,
                    status,
                    effective | (available << 16),
                    wire.as_ptr(),
                    wire.len() as u32,
                    samples.as_ptr(),
                );
            }
            previous = rows;
            last = Some(state);
            if check && state.3 >= 4 {
                let report = items
                    .iter()
                    .rev()
                    .map(|x| x.display.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\n");
                let _ = std::fs::write(root.join("check.txt"), &report);
                if !report.contains("/shop")
                    || !report.contains("500$")
                    || !report.contains("аэропорт")
                {
                    return None;
                }
                loop {
                    match unsafe { st_check_editor() } {
                        1 => break,
                        0 if since.elapsed() < Duration::from_secs(180) => {
                            crate::surfaces::tick(codec, mode, svc.as_deref_mut(), &root, reverse);
                            std::thread::sleep(Duration::from_millis(16));
                        }
                        err => {
                            let _ = std::fs::write(
                                root.join("status.txt"),
                                format!("Editor check {err}"),
                            );
                            return None;
                        }
                    }
                }
                for (id, file) in [
                    (1, "preview.bmp"),
                    (2, "menu.bmp"),
                    (3, "paused.bmp"),
                    (4, "draft.bmp"),
                    (5, "waiting.bmp"),
                    (6, "download.bmp"),
                    (7, "languages.bmp"),
                    (8, "models.bmp"),
                    (9, "setup.bmp"),
                    (10, "active.bmp"),
                ] {
                    let path: Vec<_> = root
                        .join(file)
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect();
                    let result = unsafe { st_demo(hwnd, id, path.as_ptr()) };
                    if result <= 0 {
                        let _ = std::fs::write(
                            root.join("status.txt"),
                            format!("DX9 failure {id} {file} {result}"),
                        );
                        return None;
                    }
                }
                return std::fs::write(root.join("check.txt"), report).ok();
            }
        }
        crate::surfaces::after_chat(codec, svc.as_deref_mut());
        if check && (status < 0 || since.elapsed().as_secs() > 180) {
            return None;
        }
        if demo && !check && unsafe { st_demo(hwnd, 0, null()) } == 0 {
            return None;
        }
        std::thread::sleep(Duration::from_millis(if demo || reverse.is_some() {
            16
        } else {
            32
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_features() {
        for mask in 0..2048 {
            let available = std::array::from_fn(|i| mask & (1 << i) != 0);
            let result = plan(available);
            assert_eq!(
                result.is_ok(),
                available[2] && (available[1] || available[10])
            );
            if let Ok((used, features)) = result {
                assert_eq!(features & 33, 33);
                assert!(used.iter().zip(available).all(|(&u, a)| !u || a));
                assert_ne!(used[1], used[10]);
                assert!(!used[0]);
                assert_eq!(used[10], available[10]);
                assert_eq!(features & 256 != 0, available[8]);
                assert_eq!(features & 512 != 0, available[8]);
                assert_eq!(features & 2 != 0, available[5] && available[6]);
            }
        }
    }
    #[test]
    fn client_layout() {
        let dir = std::env::var_os("SAMP_CLIENTS")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("../../target/clients"));
        for profile in &crate::profiles::PROFILES {
            let path = dir
                .join(profile.id)
                .join("samp.dll")
                .canonicalize()
                .unwrap()
                .into_os_string();
            let callbacks = &profile.methods[..11];
            let w: Vec<_> = path.encode_wide().chain([0]).collect();
            unsafe {
                // Standalone test process only. No DLL initialization or installed hooks.
                let module = LoadLibraryExW(w.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
                assert!(!module.is_null());
                assert_eq!(
                    Client::open(std::path::Path::new(&path)).unwrap().1.id,
                    profile.id
                );
                for (i, rva) in callbacks.iter().enumerate() {
                    let ptr = (module as usize + rva) as *mut c_void;
                    assert!(
                        !matches!(*ptr.cast::<u8>(), 0xe9 | 0xeb | 0xcc | 0xff),
                        "Unexpected entry at {rva:x}"
                    );
                    MinHook::create_hook(ptr, st_callback(i as u32))
                        .unwrap_or_else(|e| panic!("{} {rva:x}: {e:?}", profile.id));
                    MinHook::remove_hook(ptr).unwrap();
                }
                // Simulate an existing owner of the dialog callback on the inert image.
                for busy in [vec![], vec![5, 9], vec![0, 1], vec![7, 8], vec![7, 9]] {
                    for &i in &busy {
                        MinHook::create_hook(
                            module.add(callbacks[i]).cast(),
                            st_callback(i as u32),
                        )
                        .unwrap();
                    }
                    let mut log = String::new();
                    let flags =
                        connect(module, &mut log, profile).unwrap_or_else(|e| panic!("{e}: {log}"));
                    assert_ne!(flags & 1, 0);
                    if busy.contains(&5) {
                        assert_eq!(flags & 2, 0);
                    }
                    if busy == [7, 9] {
                        assert_eq!(flags & 768, 768);
                    }
                    if busy.contains(&8) {
                        assert_eq!(flags & 768, 0);
                    }
                    for (i, &rva) in callbacks.iter().enumerate() {
                        let ptr = module.add(rva).cast();
                        if busy.contains(&i) || log.contains(&format!("{}: queued", NAMES[i])) {
                            MinHook::remove_hook(ptr).unwrap();
                        }
                    }
                }
                FreeLibrary(module);
                println!(
                    "{} callback layouts verified: {}",
                    profile.id,
                    callbacks.len()
                );
            }
        }
    }
    #[test]
    fn settings_round_trip() {
        for page in 0..PAGES.len() as i32 {
            for mode in 0..MODES.len() as i32 {
                for flags in 0..1024 {
                    apply_settings(page, mode, flags);
                    assert_eq!(
                        unpack_action(ACTION.swap(0, Ordering::Acquire)),
                        (page as usize, mode as usize, flags)
                    );
                }
            }
        }
    }
}
