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
extern "C" fn apply_settings(mode: i32, flags: u32, profile: u32) {
    if (0..MODES.len() as i32).contains(&mode) {
        let action = 1 + mode as u32 + ((flags & SETTINGS_MASK) << 16);
        let _ = ACTION.fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
            (old >> 32 == profile as u64).then_some((profile as u64) << 32 | action as u64)
        });
    }
}

fn unpack_action(action: u32) -> (usize, u32) {
    let v = action - 1;
    ((v & 0xffff) as usize, v >> 16)
}
use crate::compat::{self, Features, SCREEN_TEXT_OFF};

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
    tagged: *const i8,
    joined: *const i8,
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
        code_page: u32,
        outgoing_alternative: i32,
    );
    fn room_controls_extra() -> u32;
    fn room_controls_status() -> u32;
    #[cfg(test)]
    fn room_font_pair_available() -> bool;
    fn room_font_status() -> u32;
    fn room_font_language(code: *const i8);
    fn renderer_start(world: *mut u32, failure: *mut u32) -> u32;
    fn material_text_start(module: HMODULE, size: u32) -> u32;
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
const SETTINGS_MASK: u32 = 8191 | preferences::SOURCE;
use crate::surfaces::OBJECT_TEXT;
pub(crate) fn screen_text_available() {
    AVAILABLE.fetch_or(SCREEN_TEXT_OFF, Ordering::Release);
}
static CHAT_EVENTS: AtomicU32 = AtomicU32::new(0);
static DISPLAY_EVENTS: AtomicU64 = AtomicU64::new(0);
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
    HudCenterShow,
    HudCenterOwned,
    HudCenterPrint,
    HudCenterFit,
    HudCenterRejected,
    MaterialObserved,
    MaterialTranslated,
    MaterialBound,
    MaterialDeviceLost,
    MaterialRejected,
    WorldLabelDrawn,
    WorldBubbleDrawn,
    RoomFontRefreshRequested,
    RoomFontRangesSubmitted,
    RoomFontRefreshRejected,
    RoomDefaultFontSupplement,
    RoomFontSupplementUnavailable,
    RoomFontNativeCoverage,
    RoomFontHookUnavailable,
    RoomControlObserved,
    RoomControlDrawn,
    UiFontUploadFailed,
    OverlaySkippedOffscreen,
    OverlayAtEndScene,
    OverlayDirect,
    OverlayAtPresent,
    OverlayPresentUnavailable,
    RoomCompositeCreated,
    RoomGlyphMissing,
    RoomFlowObserved,
    RoomFlowTranslated,
    RoomFlowNoHistory,
    RoomFlowHasHistory,
    RoomFlowCandidate,
    RoomFlowComplete,
    RoomFlowMultipleRuns,
    RoomFlowWrapped,
    RoomFlowAmbiguous,
    RoomFlowUnsupportedMesh,
    RoomFlowRejectedMesh,
    RoomFlowRejectedLayout,
    RoomFlowOverflow,
    RoomEmitterReady,
    RoomCountedDraw,
    RoomDeliveryRequested,
    RoomDeliveryDrawn,
    UnicodeTextDraw,
    UnicodeGameText,
    UnicodeMenu,
    UnicodeClient,
    UnicodeUnavailable,
    MaterialSourceBound,
}
#[unsafe(no_mangle)]
extern "C" fn st_unicode_drawn(source: u32) {
    use DisplayEvent::*;
    match source {
        0 => UnicodeTextDraw, 1 => UnicodeGameText, 2 => UnicodeMenu,
        3 => UnicodeClient, _ => UnicodeUnavailable,
    }.record();
}
#[unsafe(no_mangle)]
extern "C" fn ui_overlay_event(stage: u32) {
    use DisplayEvent::*;
    match stage {
        1 => OverlaySkippedOffscreen,
        2 => OverlayAtEndScene,
        3 => OverlayDirect,
        4 => OverlayAtPresent,
        5 => OverlayPresentUnavailable,
        _ => return,
    }.record();
}
#[unsafe(no_mangle)]
extern "C" fn ui_font_upload_failed() {
    DisplayEvent::UiFontUploadFailed.record();
}
#[unsafe(no_mangle)]
extern "C" fn room_control_drawn() {
    DisplayEvent::RoomControlDrawn.record();
}
#[unsafe(no_mangle)]
extern "C" fn room_font_event(stage: u32) {
    use DisplayEvent::*;
    match stage {
        1 => RoomFontRefreshRequested,
        2 => RoomFontRangesSubmitted,
        4 => RoomDefaultFontSupplement,
        5 => RoomFontSupplementUnavailable,
        6 => RoomFontNativeCoverage,
        7 => RoomFontHookUnavailable,
        8 => RoomCompositeCreated,
        9 => RoomGlyphMissing,
        _ => RoomFontRefreshRejected,
    }.record();
}
#[unsafe(no_mangle)]
extern "C" fn room_flow_event(stage: u32) {
    use DisplayEvent::*;
    match stage {
        0 => RoomFlowObserved,
        1 => RoomFlowTranslated,
        2 => RoomFlowNoHistory,
        3 => RoomFlowHasHistory,
        4 => RoomFlowCandidate,
        5 => RoomFlowComplete,
        6 => RoomFlowMultipleRuns,
        7 => RoomFlowWrapped,
        8 => RoomFlowAmbiguous,
        9 => RoomFlowUnsupportedMesh,
        10 => RoomFlowRejectedMesh,
        11 => RoomFlowRejectedLayout,
        12 => RoomFlowOverflow,
        13 => RoomEmitterReady,
        14 => RoomCountedDraw,
        15 => RoomDeliveryRequested,
        16 => RoomDeliveryDrawn,
        _ => return,
    }.record();
}
#[unsafe(no_mangle)]
extern "C" fn world_drawn(kind: u32) {
    match kind {
        4 => DisplayEvent::WorldBubbleDrawn.record(),
        8 => DisplayEvent::WorldLabelDrawn.record(),
        _ => {}
    }
}
#[unsafe(no_mangle)]
extern "C" fn material_event(stage: u32) {
    use DisplayEvent::*;
    match stage {
        1 => MaterialBound,
        2 => MaterialDeviceLost,
        3 => MaterialRejected,
        4 => MaterialSourceBound,
        _ => return,
    }.record();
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
    // The two SDK publishers retain source information lost in the chat ring.
    // Keep them independent of the renderer and of each other.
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
    if offset == 0 {
        return None;
    }
    unsafe {
        let entry = module.cast::<u8>().add(offset);
        let code = crate::client::copy::<0x34c>(entry as usize)?;
        let get = (entry as usize).checked_sub(distance)?;
        (code.starts_with(&[0x55,0x8b,0xec,0x83,0xe4,0xf0,0x83,0xec,0x74])
            && compat::calls(entry as usize + 0x11c, get)
            && compat::matches(get, b"\x8b\x81\x3a\x01\x00\x00\x85\xc0\x75\x03\xc2\x04\x00\x8b\x54\x24\x04\x8b\x89\x52\x01\x00\x00\x8b\x0c\x91\x8b\x50\x14\x8b\x04\x8a\xc2\x04\x00")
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
            let (mut world, mut reason) = (0, 0);
            let room = unsafe { renderer_start(&mut world, &mut reason) };
            log += &format!("Chat room capabilities: {room:#x}\n");
            if room & 1 != 0 || unsafe { room_controls_status() } != 0 {
                log += match unsafe { room_controls_status() } {
                    3 => {
                        screen_text_available();
                        "Room UI labels attached to on-screen text\n"
                    }
                    2 => "Room UI labels unavailable: measurement or draw callback busy\n",
                    _ => "Room UI labels unavailable: measurement and label drawing not verified\n",
                };
                if unsafe { room_controls_status() } == 3 {
                    let extra = unsafe { room_controls_extra() };
                    log += &format!("Room UI list values: {}, status rows: {}, field captions: {}, tabs: {}\n",
                        extra & 1 != 0, extra & 2 != 0, extra & 4 != 0, extra & 8 != 0);
                }
                log += match unsafe { room_font_status() } {
                    5 => "Room font selection attached. Check missing glyphs on demand.\n",
                    2 => "Room font selection unavailable: callback busy\n",
                    4 => "Room font loader verified. Extend ranges only when needed.\n",
                    _ => "Room font ranges, registration or deferred refresh not verified\n",
                };
            }
            log += &format!("World text adapter capabilities: {world:#x}\n");
            let missing = 12 & !(*flags | world);
            if missing != 0 {
                let detail = match reason {
                    1 => "font metrics not verified",
                    2 => "no verified text owner",
                    16 => "ambiguous renderer",
                    32 => "module enumeration failed",
                    64 => "font draw callback busy",
                    128 => "text owner callback busy",
                    _ if world != 0 => "source path not verified",
                    _ => "no compatible font renderer found",
                };
                for (bit, item) in [(4, "Chat bubbles"), (8, "3D labels")] {
                    if missing & bit != 0 {
                        log += &format!("{item} unavailable: {detail}\n");
                    }
                }
            }
            let material = unsafe { material_text_start(module, 0) };
            log += match material {
                1 => "Object text adapter active\n",
                2 => "Object text unavailable: material construction path not verified\n",
                3 => "Object text unavailable: texture binding not verified\n",
                4 => "Object text unavailable: device loss callback not verified\n",
                5 => "Object text unavailable: callback busy or installation failed\n",
                _ => "Object text unavailable: invalid module layout\n",
            };
            let flags = compat::capabilities(
                *flags, room, world, material, AVAILABLE.load(Ordering::Acquire),
            );
            AVAILABLE.store(flags, Ordering::Release);
            log += &format!("Available features: {flags:#x}\n");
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
        if profile.methods[11] == 0 {
            *log += "Cursor control unavailable. Use the client's own cursor for settings.\n";
        }
        let callbacks = callbacks(profile);
        let addresses = callbacks.map(|rva| (module as usize + rva) as *mut c_void);
        let mut originals = [null_mut(); 13];
        for (i, &addr) in addresses.iter().enumerate() {
            let name = NAMES[i];
            if callbacks[i] == 0 {
                *log += &format!("{name}: interface unavailable, skipped\n");
                continue;
            }
            let Some([entry]) = crate::client::copy::<1>(addr as usize) else {
                *log += &format!("{name}: entry unreadable, skipped\n");
                continue;
            };
            if matches!(entry, 0xe9 | 0xeb | 0xcc | 0xff) {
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
            let native_chat = owned[1];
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
            replacement::bind(originals[11], originals[12], !native_chat);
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
    tagged: CString,
    joined: Option<CString>,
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
            tagged: self.tagged.as_ptr(),
            joined: self.joined.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            display: self.display.as_ptr(),
            spans: self.spans.as_ptr(),
            runs: self.runs.as_ptr(),
            count: self.runs.len() as u32,
        }
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires a Direct3D 9 device and D3DX9"]
fn unicode_font_adapters_share_colored_pixels_after_reset() {
    crate::verified_fixture_fonts();
    unsafe extern "C" {
        fn st_check_unicode_surface(path: *const u16) -> bool;
    }
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("gpu-unicode.bmp");
    let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
    assert!(unsafe { st_check_unicode_surface(path.as_ptr()) });
    let bmp = std::fs::read(file).unwrap();
    assert_eq!(bmp.len(), 54 + 1024 * 540 * 4);
    // The existing DX9 capture writer uses a top-down DIB.
    assert_eq!(&bmp[22..26], &(-540i32).to_le_bytes());
    let background = [0x19, 0x15, 0x16];
    let row = |y: usize| {
        let start = 54 + y * 1024 * 4;
        &bmp[start..start + 1024 * 4]
    };
    for (a, b) in [(12, 72), (84, 144), (156, 216), (232, 300), (310, 350)] {
        let pixels = (a..b).map(|y| {
            row(y).as_chunks::<4>().0.iter().filter(|c| c[..3] != background).count()
        }).sum::<usize>();
        assert!(pixels > 150, "empty text row at {a}");
    }
    let mut hits = 0;
    let mut colored = 0;
    for y in 360..412 {
        assert!(row(y) == row(y + 52), "chat and dialog differ on row {y}");
        let chat = row(y).as_chunks::<4>().0;
        let uniform = row(y + 104).as_chunks::<4>().0;
        for (c, u) in chat.iter().zip(uniform) {
            assert_eq!(c[..3] != background, u[..3] != background, "coverage on row {y}");
            if c[..3] != background {
                hits += 1;
                colored += usize::from(c[2].abs_diff(c[0]) > 50);
                assert!(u[2].abs_diff(u[0]) <= 4, "a color tag leaked into the outline");
            }
        }
    }
    assert!(hits > 200 && colored > 10);
    println!("DX9 chat and dialog matched on {hits} ink pixels including {colored} colored pixels");
}

#[cfg(test)]
pub(crate) fn check_gpu_chat(docs: &[samp_text::Document], service: &mut Service) {
    crate::verified_fixture_fonts();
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
                let item = prepare(row, doc, None, enabled.then_some(&mut *service), false).unwrap();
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
    echo: Option<&samp_text::Document>,
    svc: Option<&mut Service>,
    demo: bool,
) -> Option<Prepared> {
    // A renderer can combine the SDK prefix and body in one span.
    // Keep that exact presentation separate from the model input.
    let prefix = (!demo && !row.prefix.is_empty())
        .then(|| plain(&decoded_prefix(&row, doc)));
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
    let translated = decoded(&row, echo.unwrap_or(doc), svc);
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
        joined: prefix.and_then(|p| CString::new(p + &original).ok()),
        original: CString::new(original).ok()?,
        tagged: CString::new(doc.text()).ok()?,
        display: CString::new(display).ok()?,
        _text: text,
        spans,
        runs,
    })
}

#[path = "native/session.rs"]
mod session;
pub(crate) use session::{PreviewCheck, session};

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
#[path = "native/tests.rs"]
mod tests;
