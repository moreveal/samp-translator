#![cfg(all(windows, target_arch = "x86"))]

// The embedded renderer supplies an in-place DX9 backend to the existing native owners.
extern crate samp_unicode_renderer;

// Shared provider contract and browser adapter.
#[path = "../../online.rs"]
mod contract;
mod cef;

// Client startup and game integration.
#[path = "game/client.rs"]
mod client;
#[path = "game/compat.rs"]
mod compat;
#[path = "game/interfaces.rs"]
mod interfaces;
#[path = "game/native.rs"]
mod native;
#[path = "game/profiles.rs"]
mod profiles;

// Text sources and presentation.
#[path = "display/gta.rs"]
mod gta;
#[path = "display/hud.rs"]
mod hud;
#[path = "display/replacement.rs"]
mod replacement;
#[path = "display/room_layout.rs"]
mod room_layout;
#[path = "display/surfaces.rs"]
mod surfaces;
#[path = "display/view.rs"]
mod view;
#[path = "display/world.rs"]
mod world;

// Translation and scheduling.
#[path = "translation/alignment.rs"]
mod alignment;
#[path = "translation/language.rs"]
mod language;
#[path = "translation/memory.rs"]
mod memory;
#[path = "translation/pipeline.rs"]
mod pipeline;
#[path = "translation/scheduler.rs"]
mod scheduler;
#[path = "translation/structure.rs"]
mod structure;

// Worker lifecycle and backend selection.
#[path = "runtime/accelerator.rs"]
mod accelerator;
#[path = "runtime/online.rs"]
mod online;
#[path = "runtime/service.rs"]
mod service;

// Settings and menu integration.
#[path = "settings/menu_bridge.rs"]
mod menu_bridge;
#[path = "settings/preferences.rs"]
mod preferences;
#[path = "settings/dictionary.rs"]
mod dictionary;
#[cfg(test)]
#[path = "settings/classic_menu.rs"]
mod classic_menu;
#[cfg(test)]
#[path = "settings/game_text.rs"]
mod game_text;

use client::{ChatSource, Client};

use service::Service;
use std::{
    path::PathBuf,
    ptr::{null, null_mut},
    time::Duration,
};
use view::*;
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

fn module_path(module: HMODULE) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut path = vec![0u16; 32768];
    let n = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    if n == 0 || n >= path.len() {
        return None;
    }
    Some(std::ffi::OsString::from_wide(&path[..n]).into())
}

fn cache_root() -> Option<PathBuf> {
    let root = module_path(null_mut())?.parent()?.join("SAMPTranslator");
    if std::fs::create_dir_all(&root).is_ok()
        && std::fs::write(root.join("version.txt"), env!("CARGO_PKG_VERSION")).is_ok()
    {
        return Some(root);
    }
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("SAMPTranslator");
    std::fs::create_dir_all(&root).ok()?;
    Some(root)
}
// Only the confirmed, pinned game session starts this worker. It never waits
// on a renderer lock or sends text, settings or server information.
fn start_font_cache(root: &std::path::Path) {
    let report = root.join("unicode-fonts.log");
    let worker_report = report.clone();
    let result = std::thread::Builder::new()
        .name("unicode-fonts".into())
        .spawn(move || {
            let mut delay = 5;
            loop {
                match samp_unicode_renderer::prepare() {
                    Ok(()) => {
                        let _ = std::fs::write(&worker_report, "Verified Unicode fonts are ready.\n");
                        return;
                    }
                    Err(error) => {
                        let _ = std::fs::write(
                            &worker_report,
                            format!("Unicode fonts unavailable ({error}). Retrying in {delay} seconds. Native text remains active.\n"),
                        );
                    }
                }
                std::thread::sleep(Duration::from_secs(delay));
                delay = (delay * 3).min(300);
            }
        });
    if result.is_err() {
        let _ = std::fs::write(report, "Could not start the Unicode font worker. Restart the game to retry.\n");
    }
}

fn run() -> Option<()> {
    unsafe {
        let exe = module_path(null_mut())?;
        if !exe.file_name()?.eq_ignore_ascii_case("gta_sa.exe") {
            return None;
        }
        service::prepare_launcher();
        let (module, source) = match Client::find() {
            Ok(Some(found)) => found,
            result => {
                let reason = result.err().unwrap_or("No compatible client data layout and frame callbacks within 120s.");
                let _ = std::fs::write(cache_root()?.join("status.txt"), reason);
                return None;
            }
        };
        // Keep the selected module resident while its callbacks are active.
        let mut held = null_mut();
        if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, module.cast(), &mut held) == 0
            || held != module
        {
            return None;
        }
        let root = cache_root()?;
        start_font_cache(&root);
        service::init_player_models();
        let waiting = "SA-MP client detected. Waiting for chat or connection data.";
        let _ = std::fs::write(root.join("status.txt"), waiting);
        let _ = std::fs::write(root.join("startup.log"), waiting);
        wait_for_session(&source, std::thread::sleep);
        if !native::install(module, &root, &source.profile) {
            let _ = std::fs::write(
                root.join("status.txt"),
                "Client initialization failed. See startup.log.",
            );
            return None;
        }
        cef::start(&root);
        native::session(source, root, null_mut(), None)
    }
}

// The identified client is pinned for the process lifetime. Slow game loading
// can outlast any fixed deadline. The session rechecks chat on every snapshot.
fn wait_for_session(source: &impl ChatSource, mut sleep: impl FnMut(Duration)) {
    while source.rows(0).is_none() && source.server().is_none() {
        sleep(Duration::from_millis(200));
    }
}

unsafe extern "system" fn start(_: *mut std::ffi::c_void) -> u32 {
    let mut pinned = null_mut();
    unsafe {
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_PIN,
            start as *const () as _,
            &mut pinned,
        ) != 0
        {
            let _ = std::panic::catch_unwind(run);
        }
    }
    0
}

#[unsafe(no_mangle)]
unsafe extern "system" fn DllMain(_: HMODULE, reason: u32, _: *mut std::ffi::c_void) -> i32 {
    if reason == 1 {
        unsafe {
            let h = CreateThread(null(), 0, Some(start), null(), 0, null_mut());
            if !h.is_null() {
                CloseHandle(h);
            }
        }
    }
    1
}

struct Demo;
impl ChatSource for Demo {
    fn rows(&self, mode: usize) -> Option<Vec<client::Row>> {
        let samples = match mode {
            2 => [
                "Где можно арендовать машину?",
                "Встречаемся в аэропорту.",
                "Мне нужно такси до вокзала.",
                include_str!("../../samp-text/tests/fixtures/market.utf8"),
            ],
            3 | 4 => [
                "공항에서 만나요",
                "차를 어디서 빌릴 수 있나요?",
                "택시가 필요해요.",
                "{65E5C4}서울 {FFFFFF}역에서 만나요.",
            ],
            _ => [
                "I need a taxi to the station.",
                "Where is the airport?",
                "Please stop the car.",
                "{65E5C4}Rent a stall: {FFFFFF}/shop  {FFBC79}[500$]",
            ],
        };
        Some(
            samples
                .into_iter()
                .zip(["Min_Jun", "Alex_R", "Taxi", "Market"])
                .enumerate()
                .map(|(i, (text, name))| client::Row {
                    slot: i as u32,
                    prefix: name.as_bytes().to_vec(),
                    body: text.as_bytes().to_vec(),
                    color: 0xffffff,
                    prefix_color: 0x87c9ff,
                    stamp: 0,
                })
                .collect(),
        )
    }
}

#[unsafe(no_mangle)]
extern "system" fn TranslatorPreview() -> i32 {
    std::panic::catch_unwind(|| unsafe {
        let Some(exe) = module_path(null_mut()) else {
            return 1;
        };
        if !exe
            .file_name()
            .is_some_and(|s| s.eq_ignore_ascii_case("SAMPTranslator-Test.exe"))
        {
            return 1;
        }
        let Some(root) = cache_root() else { return 1 };

        // Preview checks are offline and must exercise the pinned archive.
        // The game never consults fixture paths or waits on this operation.
        let loaded = match std::env::var_os("SAMP_TEST_FONT_PACK") {
            Some(path) => samp_unicode_renderer::load_file(path),
            None => samp_unicode_renderer::load_cached(),
        };
        if let Err(error) = loaded {
            let _ = std::fs::write(root.join("unicode-fonts.log"), format!("Preview font verification failed ({error}).\n"));
            return 4;
        }
        let arg = std::env::args_os().nth(1);
        let check = match arg.as_deref().and_then(std::ffi::OsStr::to_str) {
            Some("--check") => Some(native::PreviewCheck::Full),
            Some("--check-zh-restart") => Some(native::PreviewCheck::RestoreChineseMenu),
            _ => None,
        };
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            w!("SAMP Translator 2.5    ·    Ctrl + Alt + T"),
            WS_OVERLAPPED
                | WS_CAPTION
                | WS_SYSMENU
                | WS_MINIMIZEBOX
                | if check.is_some() { 0 } else { WS_VISIBLE },
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            760,
            490,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd.is_null() {
            return 1;
        }
        if native::session(Demo, root, hwnd, check).is_some() {
            0
        } else {
            3
        }
    })
    .unwrap_or(1)
}
#[cfg(test)]
fn verified_fixture_fonts() {
    let path = std::env::var_os("SAMP_TEST_FONT_PACK").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../third_party/samp-unicode-renderer/target/assets/fonts.bin")
    });
    if path.exists() {
        samp_unicode_renderer::load_file(path).expect("Verified fixture font archive");
    } else {
        samp_unicode_renderer::load_cached().expect("Verified offline font cache");
    }
    assert!(samp_unicode_renderer::ready());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the packaged x86 ASI"]
    fn load_packaged_asi() {
        use std::os::windows::ffi::OsStrExt;
        let path: Vec<_> = std::env::var_os("SAMP_TEST_ASI")
            .unwrap()
            .encode_wide()
            .chain([0])
            .collect();
        let module = unsafe { LoadLibraryW(path.as_ptr()) };
        assert!(!module.is_null(), "{:?}", std::io::Error::last_os_error());
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[cfg(test)]
#[path = "settings/menu_tests.rs"]
mod menu_tests;
