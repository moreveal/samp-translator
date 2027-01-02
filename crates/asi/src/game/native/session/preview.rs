use super::*;

// Saved English menu with chat, dialogs and both outgoing switches on.
// The master is paused and both world text options start off.
pub(super) const PAUSED_CHAT: u32 = 4947;
pub(super) const RESUMED_CHAT: u32 = (PAUSED_CHAT & !TRANSLATION_PAUSED) | 4 | 8;

#[unsafe(no_mangle)]
extern "C" fn preview_setting(profile: u32, expected: u32) -> bool {
    let value = ACTION.load(Ordering::Acquire);
    let pending = value as u32;
    (value >> 32) as u32 == profile
        && if expected == 0 {
            pending == 0
        } else {
            pending != 0 && unpack_action(pending) == (PREVIEW_MODE, expected)
        }
}

pub(super) fn check_switches(
    root: &std::path::Path,
    hwnd: HWND,
    state: ChatViewState,
    items: &[Prepared],
) -> Option<()> {
    if state.flags & 0xffff != PAUSED_CHAT || (state.flags >> 16) & 13 != 13
        || items.len() != 4 || items.iter().any(|row| row.original != row.display)
    {
        let _ = std::fs::write(root.join("status.txt"), "DX9 paused chat state mismatch");
        return None;
    }
    check_menu_locale(root, hwnd, 55, "chat-before.bmp")?;
    check_menu_locale(root, hwnd, 53, "paused-chat.bmp")?;
    check_menu_locale(root, hwnd, 54, "enabled-chat.bmp")
}

pub(super) fn check_resumed(
    root: &std::path::Path,
    hwnd: HWND,
    state: ChatViewState,
    items: &[Prepared],
) -> Option<()> {
    if state.flags & 0xffff != RESUMED_CHAT || !items.iter().any(|row| {
        row.raw == b"Where is the airport?" && row.original != row.display
            && row.display.to_string_lossy().contains("аэропорт")
    }) {
        let _ = std::fs::write(root.join("status.txt"), "DX9 chat did not resume after settings clicks");
        return None;
    }
    check_menu_locale(root, hwnd, 55, "chat-after.bmp")
}

pub(super) fn check_menu_locale(
    root: &std::path::Path,
    hwnd: HWND,
    id: i32,
    file: &str,
) -> Option<()> {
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
            format!("DX9 failure {id} {file} {result} ({result:#010x})"),
        );
        return None;
    }
    Some(())
}

pub(super) fn check_preview(
    root: &std::path::Path,
    hwnd: HWND,
    items: &[Prepared],
    since: std::time::Instant,
    mut tick: impl FnMut(),
) -> Option<()> {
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
                tick();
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
    // The main fixture translates incoming English, so use the opposite
    // direction here to exercise an English command on a CP1251 server.
    unsafe extern "C" {
        fn st_check_command_draft(sample: u32, mode: i32) -> i32;
    }
    let mode = crate::view::MODES.iter().position(|m| m.0 == "ru-en")?;
    let mut back = Some(crate::surfaces::Reverse::start(root, mode, false)?);
    let mut router = crate::language::Router::default();
    for (sample, file) in [(0, "command-draft.bmp"), (1, "command-id.bmp")] {
        loop {
            match unsafe { st_check_command_draft(sample, mode as i32) } {
                1 => break,
                0 if since.elapsed() < Duration::from_secs(180) && back.is_some() => {
                    crate::surfaces::tick(Page::Cp1251, mode, None, root, &mut back, &mut router);
                    std::thread::sleep(Duration::from_millis(16));
                }
                err => {
                    let _ = std::fs::write(root.join("status.txt"), format!("Command draft {sample} check {err}"));
                    return None;
                }
            }
        }
        check_menu_locale(root, hwnd, 56, file)?;
    }
    drop(back);
    for (id, file) in [
        (1, "preview.bmp"),
        (58, "mixed-fonts.bmp"),
        (59, "draft-encoding.bmp"),
        (2, "menu.bmp"),
        (3, "paused.bmp"),
        (4, "draft.bmp"),
        (5, "waiting.bmp"),
        (6, "download.bmp"),
        (80, "language-detecting.bmp"),
        (81, "language-long-ru.bmp"),
        (79, "automatic-language.bmp"),
        (7, "languages.bmp"),
        (11, "compact-menu.bmp"),
        (13, "your-language.bmp"),
        (14, "menu-original.bmp"),
        (15, "menu-draft.bmp"),
        (18, "tip-ru-power.bmp"),
        (19, "tip-ru-swap.bmp"),
        (20, "tip-ru-model.bmp"),
        (21, "tip-ru-paused.bmp"),
        (23, "tip-en-power.bmp"),
        (24, "tip-en-swap.bmp"),
        (25, "tip-en-model.bmp"),
        (26, "tip-en-paused.bmp"),
        (28, "tip-uk-power.bmp"),
        (29, "tip-uk-swap.bmp"),
        (30, "tip-uk-model.bmp"),
        (31, "tip-uk-paused.bmp"),
        (33, "tip-ru-screen.bmp"),
        (34, "tip-en-screen.bmp"),
        (35, "tip-uk-screen.bmp"),
        (51, "disabled-label.bmp"),
        (52, "disabled-bubble.bmp"),
        (16, "locale.bmp"),
        (36, "menu-moved.bmp"),
        (37, "online.bmp"),
        (38, "yandex-free.bmp"),
        (39, "yandex-cloud.bmp"),
        (40, "openai.bmp"),
        (57, "connections-local.bmp"),
        (41, "connections.bmp"),
        (46, "path-settings.bmp"),
        (50, "materials.bmp"),
        (72, "dialog-draft.bmp"),
        (60, "dictionary.bmp"),
        (61, "dictionary-ru.bmp"),
        (62, "dictionary-edit.bmp"),
        (63, "dictionary-translate.bmp"),
        (64, "dictionary-compact.bmp"),
        (65, "dictionary-search.bmp"),
        (66, "dictionary-empty.bmp"),
        (67, "dictionary-remove.bmp"),
        (68, "dictionary-menu.bmp"),
        (69, "dictionary-use.bmp"),
        (70, "dictionary-settings.bmp"),
        (71, "dictionary-clear.bmp"),
        (73, "dictionary-rename.bmp"),
        (74, "translation-cache.bmp"),
        (75, "translation-cache-clear.bmp"),
        (76, "translation-cache-entries.bmp"),
        (77, "translation-cache-remove.bmp"),
        (78, "translation-cache-saved.bmp"),
    ] {
        let path: Vec<_> = root
            .join(file)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        let render = || unsafe { st_demo(hwnd, id, path.as_ptr()) };
        let result = match id {
            41 | 57 => crate::online::preview_connections(id == 57, render),
            46 => crate::online::preview_path(render),
            60..=71 | 73 => crate::dictionary::preview(root, id, render),
            _ => render(),
        };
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
    std::fs::write(root.join("check.txt"), report).ok()?;
    check_menu_locale(root, hwnd, 47, "menu-zh-selected.bmp")
}
