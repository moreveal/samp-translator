#![windows_subsystem = "windows"]
use std::os::windows::ffi::OsStrExt;
use windows_sys::{
    Win32::{System::LibraryLoader::*, UI::WindowsAndMessaging::*},
    core::w,
};
fn main() {
    let path = std::env::current_exe()
        .unwrap()
        .with_file_name("SAMPTranslator.asi");
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let h = LoadLibraryW(wide.as_ptr());
        if !h.is_null()
            && let Some(proc) = GetProcAddress(h, c"TranslatorPreview".as_ptr().cast())
        {
            let run: unsafe extern "system" fn() -> i32 = std::mem::transmute(proc);
            let result = run();
            if std::env::args_os().nth(1).is_some_and(|s| s == "--check") {
                std::process::exit(result);
            }
            if result == 0 {
                return;
            }
        }
        if std::env::args_os().nth(1).is_some_and(|s| s == "--check") {
            std::process::exit(2);
        }
        MessageBoxW(
            std::ptr::null_mut(),
            w!("Поместите SAMPTranslator.asi рядом с SAMPTranslator-Test.exe."),
            w!("SAMP Translator"),
            MB_ICONERROR,
        );
    }
}
