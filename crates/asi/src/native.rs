use super::*;
use minhook::MinHook;
use samp_text::Page;
use std::ffi::{CString, c_void};
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

// Shared by EndScene and the optional DXUT text callback.
// Keep the existing callback chain and publish the continuation before enabling.
#[unsafe(no_mangle)]
unsafe extern "C" fn st_end_scene(
    target: *mut c_void,
    callback: *mut c_void,
    previous: *mut *mut c_void,
) -> bool {
    unsafe {
        let Ok(next) = MinHook::create_hook(target, callback) else {
            return false;
        };
        previous.write(next);
        if MinHook::enable_hook(target).is_err() {
            let _ = MinHook::remove_hook(target);
            previous.write(null_mut());
            return false;
        }
    }
    true
}
// The upper word identifies the connection that supplied the settings frame.
// The renderer can finish a click after the session thread has switched servers.
static ACTION: AtomicU64 = AtomicU64::new(0);

fn next_profile() -> u32 {
    let profile = ((ACTION.load(Ordering::Acquire) >> 32) as u32).wrapping_add(1);
    ACTION.store((profile as u64) << 32, Ordering::Release);
    profile
}

fn take_settings() -> u32 {
    ACTION.fetch_and(0xffff_ffff_0000_0000, Ordering::AcqRel) as u32
}

#[unsafe(no_mangle)]
extern "C" fn apply_settings(page: i32, mode: i32, flags: u32, profile: u32) {
    if (0..PAGES.len() as i32).contains(&page) && (0..MODES.len() as i32).contains(&mode) {
        let action = 1 + ((page as u32) << 9) + mode as u32 + ((flags & 4095) << 16);
        let _ = ACTION.fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
            (old >> 32 == profile as u64).then_some((profile as u64) << 32 | action as u64)
        });
    }
}

fn unpack_action(action: u32) -> (usize, usize, u32) {
    let v = action - 1;
    (((v >> 9) & 127) as usize, (v & 511) as usize, v >> 16)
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
    fn st_install_rpc(target: *mut c_void, slot: usize, offset: usize) -> bool;
    fn st_input(process: *mut c_void, read: *mut c_void, close: *mut c_void, cursor: *mut c_void);
    fn st_callback(index: u32) -> *mut c_void;
    fn st_bind(module: HMODULE, entry: *mut c_void, draw: *mut c_void, lost: *mut c_void);
    fn st_dxut() -> *mut c_void;
    static mut dxut_original: *mut c_void;
    fn st_surfaces(a: *mut c_void, b: *mut c_void, c: *mut c_void, d: *mut c_void, pool: bool);
    fn st_publish(
        profile: u32,
        page: i32,
        mode: i32,
        status: i32,
        flags: u32,
        external: bool,
        data: *const Message,
        count: u32,
        samples: *const *const i8,
    );
    fn room_start() -> u32;
    fn world_text_start() -> u32;
    fn st_check_editor() -> i32;
    fn st_demo(window: HWND, check: i32, image: *const u16) -> i32;
}

use crate::profiles::Profile;
const NAMES: [&str; 13] = [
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
    "history.player",
    "history.message",
];
static AVAILABLE: AtomicU32 = AtomicU32::new(815);
// Persist the opt-out so old profiles keep their original display behavior.
const SCREEN_TEXT_OFF: u32 = 1024;
pub(crate) fn screen_text_available() {
    AVAILABLE.fetch_or(SCREEN_TEXT_OFF, Ordering::Release);
}
fn screen_text_enabled(active: bool, flags: u32, available: u32) -> bool {
    active && available & SCREEN_TEXT_OFF != 0 && flags & SCREEN_TEXT_OFF == 0
}
static CHAT_EVENTS: AtomicU32 = AtomicU32::new(0);
static DISPLAY_EVENTS: AtomicU32 = AtomicU32::new(0);
// Record the first observation of each stage without file I/O in a draw call.
#[derive(Clone, Copy, Debug)]
pub(crate) enum DisplayEvent {
    MenuShow,
    MenuHide,
    MenuLookup,
    MenuOwnedField,
    MenuReplacement,
    HudShow,
    HudOwnedMessage,
    HudPrint,
    HudTranslated,
    HudFit,
}
impl DisplayEvent {
    pub(crate) fn record(self) {
        let bit = 1 << (self as u32);
        if DISPLAY_EVENTS.load(Ordering::Relaxed) & bit == 0 {
            DISPLAY_EVENTS.fetch_or(bit, Ordering::Relaxed);
        }
    }
}
#[unsafe(no_mangle)]
extern "C" fn chat_event(bit: u32) {
    CHAT_EVENTS.fetch_or(bit, Ordering::Relaxed);
}
static FRAME_SEEN: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
extern "C" fn translator_frame(width: u32, height: u32) {
    FRAME_SEEN.store((width << 16) | height, Ordering::Relaxed);
}

fn plan(mut ok: [bool; 13], dxut_available: bool) -> Result<([bool; 13], u32), &'static str> {
    if !ok[2] {
        return Err("fonts.lost unavailable");
    }
    if !ok[1] && !ok[10] {
        return Err("no frame callback");
    }
    // Keep chat entry and draw intact for late-loading row observers.
    ok[11] &= !ok[1];
    ok[12] &= !ok[1];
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
        if ok[5] && dxut_available {
            features |= 2;
        } else {
            ok[5] = false;
        }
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

// CDXUTDialog::DrawText and its GetFont call, checked independently of small text.
unsafe fn dxut(module: HMODULE, profile: &Profile) -> Option<*mut c_void> {
    let (offset, distance) = profile.dxut;
    unsafe {
        let entry = module.cast::<u8>().add(offset);
        let code = std::slice::from_raw_parts(entry, 0x34c);
        let get = std::slice::from_raw_parts(entry.sub(distance), 35);
        (code.starts_with(&[0x55,0x8b,0xec,0x83,0xe4,0xf0,0x83,0xec,0x74])
            && code[0x11c] == 0xe8
            && i32::from_le_bytes(code[0x11d..0x121].try_into().ok()?) == -(distance as i32)-0x121
            && get == b"\x8b\x81\x3a\x01\x00\x00\x85\xc0\x75\x03\xc2\x04\x00\x8b\x54\x24\x04\x8b\x89\x52\x01\x00\x00\x8b\x0c\x91\x8b\x50\x14\x8b\x04\x8a\xc2\x04\x00"
            && code[0x163..0x169] == [0x8b,0x88,4,1,0,0]
            && code[0x1a9..0x1ac] == [0xff,0x53,0x38]
            && code[0x334..0x337] == [0xff,0x52,0x38]
            && code[0x349..] == [0xc2,0x14,0]).then_some(entry.cast())
    }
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
            log += unsafe { crate::gta::install(module as usize, profile.screen) };
            log += unsafe { crate::menu_bridge::install(module as usize, profile.screen) };
            log += unsafe { crate::hud::install(module as usize, profile.screen) };
            let address = module as usize + profile.rpc;
            let offset = profile.rpc_offset;
            let rpc = profile.rpc != 0
                && crate::client::copy::<98>(address)
                    .is_some_and(|code| crate::interfaces::rpc_entry(&code))
                && unsafe {
                    st_install_rpc(address as *mut c_void, module as usize + profile.net.0, offset)
                };
            log += if rpc {
                "Outgoing RPC adapter active\n"
            } else {
                "Outgoing RPC missing, ambiguous or busy. Using editor fallback.\n"
            };
            let room = unsafe { room_start() };
            log += &format!("Chat room capabilities: {room:#x}\n");
            let world = unsafe { world_text_start() };
            log += &format!("World text adapter capabilities: {world:#x}\n");
            let flags = *flags | world | if room & 2 != 0 { 256 } else { 0 };
            let flags = flags | (AVAILABLE.load(Ordering::Acquire) & SCREEN_TEXT_OFF);
            AVAILABLE.store(flags, Ordering::Release);
            log += &format!("Active features: {flags:#x}\n");
        }
        Err(err) => log += &format!("Start failed: {err}\n"),
    }
    let _ = std::fs::write(root.join("startup.log"), log);
    result.is_ok()
}

fn callbacks(profile: &Profile) -> [usize; 13] {
    std::array::from_fn(|i| profile.methods[if i < 11 { i } else { i + 7 }])
}

unsafe fn connect(module: HMODULE, log: &mut String, profile: &Profile) -> Result<u32, String> {
    unsafe {
        st_profile(profile.methods.as_ptr(), profile.globals.as_ptr());
        let callbacks = callbacks(profile);
        let addresses = callbacks.map(|rva| (module as usize + rva) as *mut c_void);
        let mut originals = [null_mut(); 13];
        for (i, &addr) in addresses.iter().enumerate() {
            let name = NAMES[i];
            if callbacks[i] == 0 {
                *log += &format!("{name}: interface unavailable, skipped\n");
                continue;
            }
            if matches!(std::ptr::read(addr.cast::<u8>()), 0xe9 | 0xeb | 0xcc | 0xff) {
                *log += &format!("{name}: already in use, skipped\n");
                continue;
            }
            let handler = if i < 11 {
                st_callback(i as u32)
            } else {
                replacement::observer(i)
            };
            match MinHook::create_hook(addr, handler) {
                Ok(orig) => originals[i] = orig,
                Err(err) => *log += &format!("{name}: {err:?}\n"),
            }
        }
        let mut owned = originals.map(|v| !v.is_null());
        let result = (|| -> Result<u32, String> {
            let panel = dxut(module, profile);
            let (enabled, mut flags) = plan(owned, panel.is_some())?;
            // A busy callback still has a callable native entry. A missing
            // interface does not. Do not send through unresolved addresses.
            if callbacks[7] == 0 {
                flags &= !256;
            }
            if callbacks[9] == 0 {
                flags &= !512;
            }
            for i in 0..13 {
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
            st_surfaces(
                originals[3],
                originals[4],
                originals[5],
                originals[6],
                enabled[3],
            );
            st_bind(module, originals[0], originals[1], originals[2]);
            replacement::bind(originals[11], originals[12]);
            st_input(originals[7], originals[8], originals[9], originals[10]);
            for i in 0..13 {
                if enabled[i] {
                    MinHook::queue_enable_hook(addresses[i])
                        .map_err(|e| format!("{} enable: {e:?}", NAMES[i]))?;
                    *log += &format!("{}: queued\n", NAMES[i]);
                }
            }
            MinHook::apply_queued().map_err(|e| format!("activate: {e:?}"))?;
            if enabled[5] {
                if let Some(entry) = panel {
                    if st_end_scene(entry, st_dxut(), &raw mut dxut_original) {
                        *log += "DXUT text active\n";
                    } else {
                        *log += "DXUT text hook unavailable\n";
                        if !enabled[6] {
                            flags &= !2;
                        }
                    }
                } else {
                    *log += "DXUT text or font layout mismatch\n";
                }
            }
            Ok(flags)
        })();
        if result.is_err() {
            for i in 0..13 {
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
impl Prepared {
    fn message(&self) -> Message {
        Message {
            slot: self.slot,
            raw: self.raw.as_ptr(),
            len: self.raw.len() as u32,
            original: self.original.as_ptr(),
            display: self.display.as_ptr(),
            spans: self.spans.as_ptr(),
            runs: self.runs.as_ptr(),
            count: self.runs.len() as u32,
        }
    }
}

#[cfg(test)]
pub(crate) fn check_gpu_chat(docs: &[samp_text::Document], service: &mut Service) {
    unsafe extern "C" {
        fn st_check_chat(messages: *const Message, count: u32, path: *const u16) -> bool;
    }
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    std::fs::create_dir_all(&folder).unwrap();
    let before = service.revision;
    for (name, enabled) in [("gpu-original.bmp", false), ("gpu-chat.bmp", true)] {
        let items: Vec<_> = docs
            .iter()
            .enumerate()
            .map(|(slot, doc)| {
                let row = client::Row {
                    slot: slot as u32,
                    prefix: Vec::new(),
                    body: doc.raw().to_vec(),
                    color: 0xffffff,
                    prefix_color: 0xffffff,
                    stamp: 0,
                };
                let item = prepare(row, doc, enabled.then_some(&mut *service), false).unwrap();
                assert_eq!(item.display != item.original, enabled);
                item
            })
            .collect();
        let wire: Vec<_> = items.iter().map(Prepared::message).collect();
        let path: Vec<_> = folder
            .join(name)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        assert!(unsafe { st_check_chat(wire.as_ptr(), wire.len() as u32, path.as_ptr()) });
    }
    assert!(!service.busy());
    assert_eq!(service.revision, before);
}

fn plain(line: &Line) -> String {
    line.0.iter().map(|(_, x)| x.as_str()).collect()
}
fn prepare(
    mut row: client::Row,
    doc: &samp_text::Document,
    svc: Option<&mut Service>,
    demo: bool,
) -> Option<Prepared> {
    if !demo {
        row.prefix.clear();
    }
    let source = decoded(&row, doc, None);
    let spans = source
        .0
        .iter()
        .flat_map(|(color, text)| [*color, text.len() as u32])
        .chain([0, 0])
        .collect();
    let original = plain(&source);
    let translated = decoded(&row, doc, svc);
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
    let mut flags = fields.next().unwrap_or(47) as u32 & 4095;
    let legacy = (page, mode, flags);
    let prefs = preferences::dir();
    let mut connection = source.connection();
    let mut profile = next_profile();
    if !demo {
        (page, mode, flags) = preferences::load(prefs.as_deref(), connection.map(|x| x.1), legacy);
    }
    if demo && saved.is_empty() {
        page = 3;
    }
    if check {
        page = 3;
        mode = 1;
        flags = 47 | 64;
    }
    let available = AVAILABLE.load(Ordering::Acquire) | 2048 | if demo { SCREEN_TEXT_OFF } else { 0 };
    let mut last_size = 0;
    let mut recorded = 0;
    let mut recorded_display = 0;
    let mut gpu = crate::accelerator::Manager::new(&root, demo);
    let mut online = crate::online::Session::new(if check {
        None
    } else if demo {
        Some(&root)
    } else {
        prefs.as_deref()
    });
    let mut gpu_active = false;
    let mut svc: Option<Service> = None;
    let mut reverse: Option<crate::surfaces::Reverse> = None;
    let mut start = true;
    let mut last = None;
    let mut previous = Vec::new();
    let mut router = language::Router::default();
    let mut gta = crate::gta::Worker::default();
    let mut scheduler = crate::scheduler::Scheduler::default();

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
        let display = DISPLAY_EVENTS.load(Ordering::Relaxed);
        if !demo && (events != recorded || display != recorded_display) {
            use std::io::Write;
            if let Ok(mut log) = std::fs::OpenOptions::new()
                .append(true)
                .open(root.join("startup.log"))
            {
                use DisplayEvent::*;
                for stage in [MenuShow, MenuHide, MenuLookup, MenuOwnedField, MenuReplacement,
                              HudShow, HudOwnedMessage, HudPrint, HudTranslated, HudFit] {
                    if (display & !recorded_display) & (1 << stage as u32) != 0 {
                        let _ = writeln!(log, "display: {stage:?}");
                    }
                }
                recorded_display = display;
                for (i, label) in [
                    "font observer attached",
                    "chat font draw",
                    "row translated",
                    "original hovered",
                    "font device lost",
                    "chat refresh after display change",
                    "translated draw after display change",
                    "outgoing translated submit",
                    "outgoing original submit",
                    "client consumed outgoing text",
                    "Enter handled from message queue",
                    "original drawn at EndScene",
                    "language list received wheel input",
                    "language list scrolled",
                    "original drawn alongside settings",
                    "draft drawn alongside settings",
                    "Enter handled on editor thread",
                    "editor Return handler attached",
                    "editor Return handler unavailable",
                    "editor window belongs to a different thread",
                    "editor window subclass unavailable",
                    "native history populated",
                    "native history changed",
                    "native editor active",
                    "history has translated rows",
                    "replacement row matched on chat font",
                    "replacement history active",
                    "room text drawn",
                    "room translation drawn",
                    "room editor active",
                    "room translated submit",
                    "room edit applied",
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
            gta = crate::gta::Worker::default();
            profile = next_profile();
            (page, mode, flags) = preferences::load(prefs.as_deref(), current.map(|x| x.1), legacy);
            replacement::reset();
            CHAT_EVENTS.fetch_and(!(1 << 25), Ordering::Relaxed);
            previous.clear();
            svc = None;
            reverse = None;
            gpu.pair = None;
            crate::surfaces::configure(0, page as u32);
            start = true;
        }
        let action = take_settings();
        let mut toggled = 0;
        if action > 0 {
            let (old_mode, old_page, old_flags) = (mode, page, flags);

            (page, mode, flags) = unpack_action(action);
            if page != old_page {
                gta = crate::gta::Worker::default();
            }
            if mode != old_mode {
                reverse = None;
                svc = None;
            } else if page != old_page {
                if let Some(worker) = &mut svc {
                    worker.reset_decoder();
                }
                if let Some((worker, _)) = &mut gpu.pair {
                    worker.reset_decoder();
                }
            }
            if demo {
                let _ = preferences::save(&config, &format!("{page} {mode} {flags}"));
            } else if let Some(dir) = prefs.as_deref() {
                preferences::store(dir, connection.map(|x| x.1), page, mode, flags);
            }
            toggled = flags ^ old_flags;
            start |= mode != old_mode || page != old_page || toggled & 16 != 0 || toggled == 0;
        }
        let owners = [online.owner(false), online.owner(true)];
        let was_gpu = [gpu_active && !online.enabled(false), gpu_active && !online.enabled(true)];
        let routes = online.tick(&root, mode);
        let effective = flags & (available | 0xd0 | SCREEN_TEXT_OFF);
        let active = mode != 0 && flags & 16 == 0;
        let change_in = owners[0] != online.owner(false);
        let change_out = owners[1] != online.owner(true);
        if start {
            crate::surfaces::configure(if active { effective } else { 0 }, page as u32);
            scheduler = crate::scheduler::Scheduler::default();
            gta.reset_translation();
            router = language::Router::default();
            last = None;
        } else {
            if toggled != 0 {
                crate::surfaces::update_flags(if active { effective } else { 0 });
            }
            crate::surfaces::invalidate_routes(routes);
            if routes.0 & 16 != 0 { gta.reset_translation(); }
            if routes.0 & 1 != 0 || toggled & 1 != 0 { last = None; }
        }
        if routes.incoming() {
            router.invalidate_paths(routes.0);
            if let Some(worker) = &mut svc { worker.invalidate_paths(routes.0); }
            if let Some((worker, _)) = &mut gpu.pair { worker.invalidate_paths(routes.0); }
        }
        if routes.outgoing() {
            if let Some(back) = &mut reverse { back.inner().invalidate_paths(routes.0); }
            if let Some((_, Some(back))) = &mut gpu.pair { back.inner().invalidate_paths(routes.0); }
        }
        if !active {
            svc = None;
        } else if change_in || (svc.is_none() && (start || routes.incoming())) {
            let mut next = online.launch(&root, MODES[mode].0, false);
            if let (Some(next), Some(old)) = (&mut next, &mut svc) {
                next.take_paths(old, routes.0 & 1 == 0);
            }
            svc = next;
        }
        if !active || effective & 768 == 0 {
            reverse = None;
        } else if change_out || (reverse.is_none() && (start || routes.outgoing() || toggled & 768 != 0)) {
            let mut next = online.launch(&root, MODES[mode].1, true);
            if let (Some(next), Some(old)) = (&mut next, &mut reverse) {
                next.take_paths(old.inner(), false);
            }
            reverse = next.map(crate::surfaces::Reverse::shared);
        }
        // Move remote requests before the old GPU owner can be released.
        let gpu_dirs = [!online.enabled(false), !online.enabled(true)];
        if let Some((forward, back)) = &mut gpu.pair {
            if was_gpu[0] && (!gpu_dirs[0] || change_in)
                && let Some(next) = &mut svc {
                next.take_paths(forward, routes.0 & 1 == 0);
            }
            if was_gpu[1] && (!gpu_dirs[1] || change_out)
                && let (Some(next), Some(old)) = (&mut reverse, back) {
                next.inner().take_paths(old.inner(), false);
            }
        }
        start = false;
        if let Some(worker) = &mut svc
            && !worker.poll()
        {
            if let Some(id) = worker.remote {
                crate::online::observe(id, &crate::contract::Reply { status: 13, ..Default::default() });
            }
            svc = None;
            let _ = std::fs::write(
                root.join("status.txt"),
                "Model download or worker failure. Retry in settings.",
            );
        }
        let use_gpu = gpu.tick(&root, mode, active && (gpu_dirs[0] || gpu_dirs[1]), demo);
        if use_gpu && let Some((forward, back)) = &mut gpu.pair {
            if gpu_dirs[0] && (!was_gpu[0] || change_in)
                && let Some(previous) = &mut svc {
                forward.take_paths(previous, online.local_paths().0 & 1 == 0);
            }
            if gpu_dirs[1] && (!was_gpu[1] || change_out)
                && let (Some(previous), Some(next)) = (&mut reverse, back) {
                next.inner().take_paths(previous.inner(), false);
            }
        }
        if use_gpu != gpu_active {
            gpu_active = use_gpu;
            let switched = online.local_paths();
            crate::surfaces::invalidate_routes(switched);
            if switched.0 & 1 != 0 { last = None; }
            if switched.0 & 16 != 0 { gta.reset_translation(); }
        }
        if !demo {
            crate::gta::configure(screen_text_enabled(active, flags, available));
            crate::cef::configure(active && flags & 2048 == 0);
        }
        let (svc, reverse) = if let Some((forward, back)) = gpu.pair.as_mut().filter(|_| use_gpu) {
            (
                if online.enabled(false) { svc.as_mut() } else { Some(forward) },
                if online.enabled(true) { &mut reverse } else { back },
            )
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
        let (rows, external) = replacement::snapshot(&source, mode, demo);
        let visible = !external || events & (1 << 25) != 0;
        let state = (
            page,
            mode,
            status,
            svc.as_ref().map_or(0, |s| s.revision),
            router.poll(),
            external,
            visible,
        );
        if !demo && !external && !rows.is_empty() {
            chat_event(1 << 21);
            if !previous.is_empty() && previous != rows {
                chat_event(1 << 22);
            }
        }
        if external {
            chat_event(1 << 26);
        }
        let refresh = last != Some(state) || previous != rows;
        let mut items: Vec<Prepared> = Vec::new();
        crate::scheduler::Cycle {
            page: codec,
            mode,
            root: &root,
            service: svc.as_deref_mut(),
            reverse,
            router: &mut router,
            display: (active && !demo).then_some(&mut gta),
        }.dispatch(&mut scheduler, |mut svc, router| {
            if refresh {
                items = rows
                    .iter()
                    .rev()
                    .filter_map(|r| {
                        let doc = samp_text::Document::new(&r.body, codec, &[]).ok()?;
                        prepare(
                            r.clone(),
                            &doc,
                            if !visible {
                                None
                            } else if effective & 1 != 0 && !demo && !r.prefix.is_empty() {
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
            }
        });
        if refresh {
            if !demo && items.iter().any(|i| i.original != i.display) {
                chat_event(1 << 24);
            }
            let wire: Vec<_> = items.iter().map(Prepared::message).collect();
            // Show one real non-ASCII line under each encoding in the menu.
            // Ambiguous bytes never silently change the server encoding.
            let sample = rows.iter().rev().find(|r| !r.body.is_ascii());
            let previews = PAGES.map(|(codec, _)| {
                let s = sample
                    .and_then(|r| samp_text::Document::new(&r.body, codec, &[]).ok())
                    .map(|doc| {
                        doc.spans()
                            .filter_map(|(k, t)| match k {
                                samp_text::Kind::Color(_) => None,
                                samp_text::Kind::Newline
                                | samp_text::Kind::Tab
                                | samp_text::Kind::Control => Some(" "),
                                _ => Some(t),
                            })
                            .collect::<String>()
                    })
                    .unwrap_or_default();
                CString::new(s).unwrap_or_default()
            });
            let samples = previews.each_ref().map(|s| s.as_ptr());
            // The C++ consumer copies all strings before returning.
            unsafe {
                st_publish(
                    profile,
                    page as i32,
                    mode as i32,
                    status,
                    effective | (available << 16),
                    external,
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
                            crate::surfaces::tick(
                                codec,
                                mode,
                                svc.as_deref_mut(),
                                &root,
                                reverse,
                                &mut router,
                            );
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
                    (11, "encoding.bmp"),
                    (12, "model-error.bmp"),
                    (13, "your-language.bmp"),
                    (14, "menu-original.bmp"),
                    (15, "menu-draft.bmp"),
                    (18, "tip-ru-power.bmp"),
                    (19, "tip-ru-swap.bmp"),
                    (20, "tip-ru-model.bmp"),
                    (21, "tip-ru-paused.bmp"),
                    (22, "tip-ru-fallback.bmp"),
                    (23, "tip-en-power.bmp"),
                    (24, "tip-en-swap.bmp"),
                    (25, "tip-en-model.bmp"),
                    (26, "tip-en-paused.bmp"),
                    (27, "tip-en-fallback.bmp"),
                    (28, "tip-uk-power.bmp"),
                    (29, "tip-uk-swap.bmp"),
                    (30, "tip-uk-model.bmp"),
                    (31, "tip-uk-paused.bmp"),
                    (32, "tip-uk-fallback.bmp"),
                    (33, "tip-ru-screen.bmp"),
                    (34, "tip-en-screen.bmp"),
                    (35, "tip-uk-screen.bmp"),
                    (16, "locale.bmp"),
                    (36, "menu-moved.bmp"),
                    (37, "online.bmp"),
                    (38, "yandex-free.bmp"),
                    (39, "yandex-cloud.bmp"),
                    (40, "openai.bmp"),
                    (41, "connections.bmp"),
                    (42, "gpu-download.bmp"),
                    (43, "gpu-ready.bmp"),
                    (44, "gpu-unavailable.bmp"),
                    (45, "gpu-help.bmp"),
                    (46, "path-settings.bmp"),
                ] {
                    let path: Vec<_> = root
                        .join(file)
                        .as_os_str()
                        .encode_wide()
                        .chain([0])
                        .collect();
                    let render = || unsafe { st_demo(hwnd, id, path.as_ptr()) };
                    let result = if id == 46 { crate::online::preview_path(render) } else { render() };
                    if result <= 0 {
                        let _ = std::fs::write(
                            root.join("status.txt"),
                            format!("DX9 failure {id} {file} {result} ({result:#010x})"),
                        );
                        return None;
                    }
                }
                // Include DX9 Present. Keep resets, screenshots and disk I/O
                // outside the samples. The hidden device has no game workload.
                let mut samples = [0u128; 100];
                for elapsed in &mut samples {
                    let began = std::time::Instant::now();
                    let result = unsafe { st_demo(hwnd, 17, null()) };
                    *elapsed = began.elapsed().as_micros();
                    if result <= 0 {
                        let _ = std::fs::write(
                            root.join("status.txt"),
                            format!("DX9 timing pass failed ({result})"),
                        );
                        return None;
                    }
                }
                let raw = samples.map(|n| n.to_string()).join("\n");
                samples.sort_unstable();
                let timing = format!(
                    "DX9 preview chat and menu, 100 submissions including Present. Median {} us, p95 {} us, max {} us.",
                    (samples[49] + samples[50]) / 2,
                    samples[94],
                    samples[99]
                );
                std::fs::write(root.join("frame-times.txt"), timing).ok()?;
                std::fs::write(root.join("frame-times-us.txt"), raw).ok()?;
                return std::fs::write(root.join("check.txt"), report).ok();
            }
        }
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

#[unsafe(no_mangle)]
unsafe extern "C" fn room_attach(
    site: *mut c_void,
    callback: *mut c_void,
    previous: *mut *mut c_void,
) -> bool {
    unsafe { st_end_scene(site, callback, previous) }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn room_original(raw: *const u8, len: u32, color: u32) {
    unsafe extern "C" {
        fn room_span(text: *const u8, length: u32, color: u32);
    }
    if raw.is_null() || !(1..=4096).contains(&len) {
        return;
    }
    let bytes = unsafe { std::slice::from_raw_parts(raw, len as usize) };
    if let Ok(doc) = samp_text::Document::new(bytes, Page::Utf8, &[]) {
        let mut rgb = color;
        for (kind, span) in doc.spans() {
            if let samp_text::Kind::Color(c) = kind {
                rgb = c;
            } else {
                unsafe { room_span(span.as_ptr(), span.len() as u32, rgb) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_redraw_tracks_content_and_owner() {
        unsafe extern "C" {
            fn st_check_chat_version() -> bool;
        }
        assert!(unsafe { st_check_chat_version() });
    }
    #[test]
    fn outgoing_rpc_preserves_routes_and_headers() {
        unsafe extern "C" {
            fn st_check_rpc() -> bool;
        }
        assert!(unsafe { st_check_rpc() });
    }
    #[test]
    fn editor_preserves_ansi_and_unicode_characters() {
        unsafe extern "C" {
            fn st_check_editor_encoding() -> bool;
        }
        assert!(unsafe { st_check_editor_encoding() });
    }

    #[test]
    fn screen_text_switch_is_independent_and_defaults_on() {
        for flags in 0..1024 {
            assert!(screen_text_enabled(true, flags, SCREEN_TEXT_OFF));
            assert!(!screen_text_enabled(true, flags | SCREEN_TEXT_OFF, SCREEN_TEXT_OFF));
            assert!(!screen_text_enabled(false, flags, SCREEN_TEXT_OFF));
            assert!(!screen_text_enabled(true, flags, 815));
        }
    }
    #[test]
    fn independent_features() {
        for mask in 0..8192 {
            let available = std::array::from_fn(|i| mask & (1 << i) != 0);
            let result = plan(available, false);
            assert_eq!(
                result.is_ok(),
                available[2] && (available[1] || available[10])
            );
            if let Ok((used, features)) = result {
                assert_eq!(features & 33, 33);
                assert!(used.iter().zip(available).all(|(&u, a)| !u || a));
                assert_ne!(used[1], used[10]);
                assert!(!used[0]);
                assert_eq!(used[11], !available[1] && available[11]);
                assert_eq!(used[12], !available[1] && available[12]);
                assert_eq!(used[10], available[10]);
                assert_eq!(features & 256 != 0, available[8]);
                assert_eq!(features & 512 != 0, available[8]);
                assert_eq!(features & 2 != 0, available[5] && available[6]);
                let (with_dxut, flags) = plan(available, true).unwrap();
                assert_eq!(with_dxut[5], available[5]);
                assert_eq!(flags & 2 != 0, available[5]);
            }
        }
    }
    #[test]
    fn room_profile() {
        let Some(path) = std::env::var_os("SAMP_TEST_ROOM") else {
            return;
        };
        unsafe extern "C" {
            fn room_layout(module: HMODULE, sites: *mut *mut c_void) -> u32;
        }
        let name: Vec<_> = path.encode_wide().chain([0]).collect();
        unsafe {
            let image = LoadLibraryExW(name.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
            assert!(!image.is_null());
            let mut sites = [null_mut(); 9];
            assert_eq!(room_layout(image, sites.as_mut_ptr()), 511);
            for index in [0, 2, 3, 5, 7] {
                // Inert image only. No plugin entry point or callback is executed.
                MinHook::create_hook(sites[index], st_callback(0)).unwrap();
                MinHook::remove_hook(sites[index]).unwrap();
            }
            let mut second = [null_mut(); 9];
            assert_eq!(room_layout(image, second.as_mut_ptr()), 511);
            assert_eq!(sites, second);
            // A private, non-executable copy with no export directory should
            // resolve the same UI operations. Never change the loaded image.
            let file = std::fs::read(path).unwrap();
            let u32_at = |i| u32::from_le_bytes(file[i..i + 4].try_into().unwrap()) as usize;
            let pe = u32_at(60);
            let section_table = pe + 24 + (u32_at(pe + 20) & 65535);
            let mut copy = vec![0u8; u32_at(pe + 80)];
            let headers = u32_at(pe + 84);
            copy[..headers].copy_from_slice(&file[..headers]);
            copy[pe + 120..pe + 128].fill(0);
            for i in 0..(u32_at(pe + 4) >> 16) {
                let header = section_table + i * 40;
                if u32_at(header + 36) & 0x20000000 != 0 {
                    let start = u32_at(header + 12);
                    let len = u32_at(header + 8).min(u32_at(header + 16));
                    let offset = u32_at(header + 20);
                    copy[start..start + len].copy_from_slice(&file[offset..offset + len]);
                }
            }
            assert_eq!(
                room_layout(copy.as_mut_ptr().cast(), second.as_mut_ptr()),
                511
            );
            for (index, &site) in sites.iter().enumerate() {
                let pos = site as usize - image as usize;
                copy[pos] ^= 1;
                assert_eq!(
                    room_layout(copy.as_mut_ptr().cast(), second.as_mut_ptr()),
                    511 ^ (1 << index)
                );
                copy[pos] ^= 1;
            }
            FreeLibrary(image);
        }
    }
    #[test]
    fn client_layout() {
        replacement::verify_delivery();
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
            let w: Vec<_> = path.encode_wide().chain([0]).collect();
            unsafe {
                // Standalone test process only. No DLL initialization or installed hooks.
                let module = LoadLibraryExW(w.as_ptr(), null_mut(), DONT_RESOLVE_DLL_REFERENCES);
                assert!(!module.is_null());
                let detected = Client::open(std::path::Path::new(&path)).unwrap().1;
                assert_eq!(detected.id, profile.id);
                assert_eq!(detected.methods, profile.methods, "{}", profile.id);
                let profile = &detected;
                let callbacks = callbacks(profile);
                assert_ne!(detected.rpc, 0);
                let rpc = module as usize + detected.rpc;
                assert!(crate::interfaces::rpc_entry(&crate::client::copy::<98>(rpc).unwrap()));
                MinHook::create_hook(rpc as *mut c_void, st_callback(7)).unwrap();
                MinHook::remove_hook(rpc as *mut c_void).unwrap();
                unsafe extern "C" {
                    fn st_check_prompt(module: *mut c_void, draw: usize, font: usize) -> bool;
                }
                let [draw, font] = [profile.methods[5], profile.methods[6]];
                assert!(st_check_prompt(module.cast(), draw, font), "{}", profile.id);
                assert!(!st_check_prompt(module.cast(), draw, font + 1));
                let entry = dxut(module, profile).expect("DXUT profile");
                crate::gta::check_layout(module as usize, profile.screen);
                crate::menu_bridge::check_layout(module as usize, profile.screen);
                crate::hud::check_layout(module as usize, profile.screen);
                MinHook::create_hook(entry, st_dxut()).unwrap();
                assert!(dxut(module, profile).is_some());
                MinHook::remove_hook(entry).unwrap();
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
                for busy in [
                    vec![],
                    vec![5, 9],
                    vec![0, 1],
                    vec![1, 11],
                    vec![1, 12],
                    vec![7, 8],
                    vec![6],
                    vec![7, 9],
                ] {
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
                    if busy.is_empty() {
                        assert_eq!(flags, 815, "{}: {log}", profile.id);
                    }
                    assert_ne!(flags & 1, 0);
                    for i in [11, 12] {
                        assert_eq!(
                            log.contains(&format!("{}: queued", NAMES[i])),
                            busy.contains(&1) && !busy.contains(&i)
                        );
                    }
                    if !busy.contains(&5) {
                        assert!(log.contains("DXUT text active"), "{log}");
                        MinHook::remove_hook(entry).unwrap();
                    }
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
        let a = next_profile();
        apply_settings(2, 1, 768, a);
        let b = next_profile();
        assert_eq!(take_settings(), 0);
        apply_settings(3, 2, 47, b);
        apply_settings(2, 1, 768, a);
        assert_eq!(unpack_action(take_settings()), (3, 2, 47));
        let profile = next_profile();
        apply_settings(3, 2, 47, b);
        assert_eq!(take_settings(), 0);
        for page in 0..PAGES.len() as i32 {
            for mode in 0..MODES.len() as i32 {
                for flags in 0..2048 {
                    apply_settings(page, mode, flags, profile);
                    assert_eq!(
                        unpack_action(take_settings()),
                        (page as usize, mode as usize, flags)
                    );
                }
            }
        }
    }
}
