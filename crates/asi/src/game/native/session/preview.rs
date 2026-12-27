use super::*;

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
    std::fs::write(root.join("check.txt"), report).ok()?;
    check_menu_locale(root, hwnd, 47, "menu-zh-selected.bmp")
}
