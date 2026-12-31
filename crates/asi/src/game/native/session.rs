use super::*;
use samp_text::detection::Detector;

fn server_language(mode: usize) -> &'static str {
    MODES[mode].0.split_once('-').map_or("", |(src, _)| src)
}

use chat_frame::publish_chat;
use diagnostics::Diagnostics;
use preview::{check_menu_locale, check_preview};
use translators::{ActiveWorkers, Translators, WorkerSettings};

const CHAT_TRANSLATION: u32 = 1;
use compat::PAUSED as TRANSLATION_PAUSED;
const OUTGOING_CHAT: u32 = 256;
const DIALOG_REPLIES: u32 = 512;
const OUTGOING_INPUT: u32 = OUTGOING_CHAT | DIALOG_REPLIES;
const MENU_LOCALE_MASK: u32 = 3 << 6;
const CHINESE_MENU: u32 = 3 << 6;
const PREVIEW_MODE: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreviewCheck {
    Full,
    RestoreChineseMenu,
}

#[path = "session/chat_frame.rs"]
mod chat_frame;
#[path = "session/diagnostics.rs"]
mod diagnostics;
#[path = "session/preview.rs"]
mod preview;
#[path = "session/translators.rs"]
mod translators;

#[derive(Clone, Copy, PartialEq, Eq)]
struct ChatViewState {
    page: usize,
    outgoing_alternative: Option<Page>,
    mode: usize,
    status: i32,
    answer_revision: u64,
    routed_revision: u64,
    replacement_history: bool,
    visible: bool,
    flags: u32,
}

pub(crate) fn session(
    source: impl ChatSource,
    root: PathBuf,
    hwnd: HWND,
    preview_check: Option<PreviewCheck>,
) -> Option<()> {
    let demo = !hwnd.is_null();
    let check = preview_check == Some(PreviewCheck::Full);
    let config = root.join(if preview_check.is_some() {
        "test-zh-settings.txt"
    } else if demo {
        "test-settings.txt"
    } else {
        "settings.txt"
    });
    let saved = std::fs::read_to_string(&config).unwrap_or_default();
    let mut fields = saved
        .split_whitespace()
        .map(|x| x.parse::<usize>().unwrap_or_default());
    fields.next(); // Discard the installation-wide legacy page index.
    let mut mode = fields.next().unwrap_or_default() % MODES.len();
    let mut flags = fields.next().unwrap_or(47) as u32 & SETTINGS_MASK;
    let legacy = (mode, flags);
    let prefs = preferences::dir();
    let mut resolver = client::Resolver::default();
    let mut connection = resolver.connection(source.server());
    let mut profile = next_profile();
    crate::dictionary::connect(prefs.as_deref(), connection.address.filter(|_| !demo), profile);
    if !demo {
        (mode, flags) = preferences::load(prefs.as_deref(), connection.address, legacy);
    }
    let mut saved_page = if demo {
        Some(Page::Utf8)
    } else {
        preferences::detected(prefs.as_deref(), connection.address)
    };
    let mut detector = Detector::new(saved_page);
    let mut page = detector.active(server_language(mode)) as usize;
    if check {
        mode = PREVIEW_MODE;
        flags = preview::PAUSED_CHAT;
    }
    let features = Features::session(AVAILABLE.load(Ordering::Acquire), demo);
    if preview_check == Some(PreviewCheck::RestoreChineseMenu) {
        if (mode, flags & MENU_LOCALE_MASK) != (PREVIEW_MODE, CHINESE_MENU) {
            let _ = std::fs::write(
                root.join("status.txt"),
                "DX9 did not reload the saved Chinese menu",
            );
            return None;
        }
        publish_chat(
            profile,
            ChatViewState {
                page,
                outgoing_alternative: None,
                mode,
                status: 0,
                answer_revision: 0,
                routed_revision: 0,
                replacement_history: false,
                visible: true,
                flags: features.select(mode, flags).frame,
            },
            demo,
            &[],
        );
        check_menu_locale(&root, hwnd, 48, "menu-zh-restored.bmp")?;
        return check_menu_locale(&root, hwnd, 49, "menu-zh-font-fallback.bmp");
    }
    let mut diagnostics = Diagnostics::default();
    let mut translators = Translators::new(
        &root,
        if check {
            None
        } else if demo {
            Some(&root)
        } else {
            prefs.as_deref()
        },
    );
    let mut start = true;
    let mut last = None;
    let mut previous = Vec::new();
    let mut echoes = crate::surfaces::ChatRows::default();
    let mut router = language::Router::default();
    let mut gta = crate::gta::Worker::default();
    let mut scheduler = crate::scheduler::Scheduler::default();
    let mut preview_checked = false;

    let _ = std::fs::write(
        root.join("status.txt"),
        if demo {
            "DX9 test"
        } else {
            "SA-MP · waiting for first frame · startup.log"
        },
    );
    let since = std::time::Instant::now();
    let mut listener = crate::dictionary::Listener::default();
    let mut dictionary_translation = crate::dictionary::Translator::default();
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
        let events = diagnostics.record(&root, demo);
        let current = resolver.connection(source.server());
        if current != connection {
            connection = current;
            gta = crate::gta::Worker::default();
            profile = next_profile();
            crate::dictionary::connect(prefs.as_deref(), current.address.filter(|_| !demo), profile);
            (mode, flags) = preferences::load(prefs.as_deref(), current.address, legacy);
            replacement::reset();
            CHAT_EVENTS.fetch_and(!(1 << 25), Ordering::Relaxed);
            saved_page = preferences::detected(prefs.as_deref(), current.address);
            detector = Detector::new(saved_page);
            translators.reset_connection();
            crate::surfaces::configure(0, page as u32);
            start = true;
        }
        dictionary_translation.tick(&root);
        let action = take_settings();
        if preview_checked
            && (action == 0 || {
                let (new_mode, new_flags) = unpack_action(action);
                (new_mode, new_flags & MENU_LOCALE_MASK) != (mode, CHINESE_MENU)
            })
        {
            let _ = std::fs::write(
                root.join("status.txt"),
                "DX9 Chinese menu did not submit the expected settings",
            );
            return None;
        }
        let mut toggled = 0;
        if action > 0 {
            let (old_mode, old_flags) = (mode, flags);

            (mode, flags) = unpack_action(action);
            flags = features.save(old_flags, flags);
            if mode != old_mode {
                translators.reset_direction();
            }
            if demo {
                let saved = preferences::save(&config, &format!("auto {mode} {flags}"));
                if preview_checked {
                    if let Err(error) = saved {
                        let _ = std::fs::write(
                            root.join("status.txt"),
                            format!("DX9 could not save the Chinese menu: {error}"),
                        );
                        return None;
                    }
                    return Some(());
                }
            } else if let Some(dir) = prefs.as_deref() {
                preferences::store(dir, connection.address, mode, flags);
            }
            toggled = flags ^ old_flags;
            start |= mode != old_mode
                || toggled & TRANSLATION_PAUSED != 0
                || toggled == 0;
        }
        let (rows, external) = replacement::snapshot(&source, mode, demo);
        let language = server_language(mode);
        // Both CChat and the replacement SDK producers expose original bytes.
        // Keep the previous tail across reconnect to exclude retained old rows.
        if !demo && rows != previous {
            let retained = client::retained(&previous, &rows);
            for row in &rows[retained..] {
                detector.observe(&row.body, language);
            }
            let trusted = detector.trusted();
            if saved_page != trusted
                && let (Some(dir), Some(address)) = (prefs.as_deref(), connection.address)
                && preferences::remember(dir, address, trusted).is_ok()
            {
                saved_page = trusted;
            }
        }
        let codec = detector.active(language);
        if !demo {
            let state = if detector.trusted().is_some() {
                "monitoring"
            } else if detector.confirmed().is_some() {
                "confirmed"
            } else {
                "provisional"
            };
            diagnostics.encoding(&root, codec, state);
        }
        let decoder_changed = codec as usize != page;
        if decoder_changed {
            page = codec as usize;
            gta = crate::gta::Worker::default();
            translators.reset_decoder();
        }
        let selected = features.select(mode, flags);
        if !demo {
            diagnostics.selection(&root, &selected);
        }
        let route_update = translators.update_routes(&root, mode, selected.flags & OBJECT_TEXT != 0);
        let routes = route_update.changes;
        let effective = selected.flags;
        let active = selected.active;
        if start && !demo {
            let target = MODES[mode].0.split_once('-').map_or("", |(_, dst)| dst);
            let name = CString::new(target).unwrap();
            unsafe { room_font_language(name.as_ptr()) };
        }
        if start || decoder_changed {
            crate::surfaces::configure(if active { effective } else { 0 }, page as u32);
            echoes = Default::default();
            scheduler = crate::scheduler::Scheduler::default();
            gta.reset_translation();
            router = language::Router::default();
            last = None;
        } else {
            if toggled != 0 {
                crate::surfaces::update_flags(if active { effective } else { 0 });
            }
            crate::surfaces::invalidate_routes(routes);
            if routes.0 & 16 != 0 {
                gta.reset_translation();
            }
            if routes.0 & CHAT_TRANSLATION as u16 != 0 || toggled & CHAT_TRANSLATION != 0 {
                last = None;
            }
        }
        if routes.incoming() {
            router.invalidate_paths(routes.0);
        }
        let worker_switch = translators.advance(
            &root,
            route_update,
            WorkerSettings {
                mode,
                demo,
                active,
                outgoing_enabled: effective & OUTGOING_INPUT != 0,
                restart: start,
                outgoing_toggled: toggled & OUTGOING_INPUT != 0,
            },
        );
        start = false;
        if let Some(switched) = worker_switch {
            crate::surfaces::invalidate_routes(switched);
            if switched.0 & CHAT_TRANSLATION as u16 != 0 {
                last = None;
            }
            if switched.0 & 16 != 0 {
                gta.reset_translation();
            }
        }
        if !demo {
            crate::gta::configure(selected.enabled & SCREEN_TEXT_OFF != 0);
            crate::cef::configure(selected.enabled & 2048 != 0);
        }
        let workers = translators.active_workers();
        let status = workers.status(active);
        let ActiveWorkers {
            forward: mut service,
            reverse,
        } = workers;
        let visible = !external || events & (1 << 25) != 0;
        let state = ChatViewState {
            page,
            outgoing_alternative: detector.outgoing_alternative(language),
            mode,
            status,
            answer_revision: service.as_ref().map_or(0, |s| s.revision),
            routed_revision: router.poll(),
            replacement_history: external,
            visible,
            flags: selected.frame,
        };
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
        let chat_paths = CHAT_TRANSLATION | OUTGOING_INPUT;
        if last.is_none() || previous != rows || routes.outgoing() || toggled & chat_paths != 0 {
            let include = active && !demo && effective & chat_paths != 0;
            crate::online::update_chat_history(if include { &rows } else { &[] }, codec);
        }
        let mut fresh_from = rows.len();
        if refresh && !demo && visible {
            // Start a fresh observation when the history provider changes.
            let old = if last.is_some_and(|s| !s.visible || s.replacement_history != external) {
                &[][..]
            } else {
                &previous[..]
            };
            fresh_from = echoes.update(old, &rows, codec);
        }
        let mut items: Vec<Prepared> = Vec::new();
        crate::scheduler::Cycle {
            page: codec,
            mode,
            root: &root,
            service: service.as_deref_mut(),
            reverse,
            router: &mut router,
            display: (active && !demo).then_some(&mut gta),
        }
        .dispatch(&mut scheduler, |mut service, router| {
            if refresh {
                items = rows
                    .iter()
                    .enumerate()
                    .rev()
                    .filter_map(|(i, r)| {
                        let doc = samp_text::Document::new(&r.body, codec, &[]).ok()?;
                        let echo = if active && visible && effective & CHAT_TRANSLATION != 0 {
                            echoes.get(i)
                        } else {
                            None
                        };
                        let mut worker = if !visible {
                                None
                            } else if effective & CHAT_TRANSLATION != 0
                                && !demo
                                && !r.prefix.is_empty()
                            {
                                router.select(&root, mode, echo.unwrap_or(&doc), service.as_deref_mut())
                            } else if effective & CHAT_TRANSLATION != 0 {
                                service.as_deref_mut()
                            } else {
                                None
                            };
                        if let Some(s) = &mut worker { s.fresh = i >= fresh_from; }
                        let item = prepare(r.clone(), &doc, echo, worker.as_deref_mut(), demo);
                        if let Some(s) = worker { s.fresh = false; }
                        item
                    })
                    .collect();
            }
        });
        if !demo {
            listener.tick(&root, mode, &rows, &previous, codec,
                active && visible && effective & CHAT_TRANSLATION != 0, service.as_deref_mut());
        }
        if refresh {
            publish_chat(profile, state, demo, &items);
            previous = rows;
            last = Some(state);
            if check && flags == preview::PAUSED_CHAT {
                preview::check_switches(&root, hwnd, state, &items)?;
                continue;
            }
            if check && state.answer_revision >= 4 {
                if flags == preview::RESUMED_CHAT {
                    preview::check_resumed(&root, hwnd, state, &items)?;
                    // Restore the original preview setup for the remaining captures.
                    apply_settings(mode as i32, 47 | 64 | OBJECT_TEXT, profile);
                    continue;
                }
                check_preview(&root, hwnd, &items, since, || {
                    crate::surfaces::tick(
                        codec,
                        mode,
                        service.as_deref_mut(),
                        &root,
                        reverse,
                        &mut router,
                    )
                })?;
                preview_checked = true;
                continue;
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
