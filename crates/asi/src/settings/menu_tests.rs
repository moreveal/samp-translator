//! Real offline CPU model checks. No native dialog, selection or network calls.
use crate::{
    pipeline::{Output, render},
    service::{MODEL_FIXTURE, Service},
};
use samp_text::{Document, Page};
use std::time::{Duration, Instant};

const MENU: u16 = 2;
const LABEL: u16 = 8;
const BASE: u32 = 0x445566;

fn cpu(pair: &'static str) -> Service {
    let root = std::env::var_os("SAMP_TEST_ROOT").unwrap();
    let mut service = Service::installed(root.into(), pair).unwrap();
    let start = Instant::now();
    while !service.ready {
        assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(2));
    }
    service
}

fn doc(value: &str) -> Document {
    Document::new(value.as_bytes(), Page::Utf8, &[]).unwrap()
}

fn finish(svc: &mut Service, surface: u16, body: &Document) -> String {
    let start = Instant::now();
    loop {
        assert!(svc.poll() && start.elapsed() < Duration::from_secs(15));
        let result = render(body, svc, surface, false);
        if matches!(result, Output::Pending) {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        return result.tagged(BASE).expect("final incoming translation");
    }
}

fn warm(svc: &mut Service, surface: u16, body: &Document) -> String {
    let before = svc.revision;
    let value = render(body, svc, surface, false)
        .tagged(BASE)
        .expect("one render pass");
    assert!(svc.available() && svc.revision == before);
    value
}

#[test]
#[ignore = "requires installed offline ru-en model and DX9"]
fn colored_player_tablist_uses_native_column_stops() {
    use std::{ffi::CString, os::windows::ffi::OsStrExt, path::PathBuf};
    unsafe extern "C" {
        fn st_check_list(cells: *const *const i8, path: *const u16, whole: bool) -> bool;
    }
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut service = cpu("ru-en");
    let mut cells = Vec::new();
    let mut rows = Vec::new();
    for row in include_str!("../../../../tests/loopback/translator.pwn")
        .split_once("new const playerMenuRows[][96] = {").unwrap().1
        .lines().filter_map(|line| line.trim().strip_prefix('"'))
        .take(36)
    {
        let value = row.split_once('"').unwrap().0;
        let (left, right) = value.split_once("\\t").unwrap_or((value, ""));
        let raw = Page::Cp1251.encode_display(left, 256).unwrap();
        let source = Document::new(&raw, Page::Cp1251, &[]).unwrap();
        let translation = finish(&mut service, MENU, &source);
        assert!(translation.starts_with(&left[..8]), "{translation}");
        assert_ne!(translation, left);
        assert_eq!(warm(&mut service, MENU, &source), translation);
        println!("TABLIST {left} -> {translation}");
        let full = value.replace("\\t", "\t");
        let bytes = Page::Cp1251.encode_display(&full, 256).unwrap();
        let body = Document::new(&bytes, Page::Cp1251, &[]).unwrap();
        let rendered = finish(&mut service, MENU, &body);
        let expected = if right.is_empty() { translation.clone() } else { format!("{translation}\t{right}") };
        assert_eq!(rendered, expected, "{value}");
        rows.push(CString::new(rendered).unwrap());
        cells.push(CString::new(translation).unwrap());
        cells.push(CString::new(right).unwrap());
    }
    assert_eq!(cells.len(), 72);
    drop(service);
    drop(_guard);
    let folder = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap()).join("preview");
    std::fs::create_dir_all(&folder).unwrap();
    for (name, data, whole) in [
        ("player-list.bmp", &cells[..36], false),
        ("player-list-bottom.bmp", &cells[36..], false),
        ("player-inline.bmp", &rows[..18], true),
        ("player-inline-bottom.bmp", &rows[18..], true),
    ] {
        let pointers: Vec<_> = data.iter().map(|s| s.as_ptr()).collect();
        let path: Vec<u16> = folder.join(name).as_os_str().encode_wide().chain([0]).collect();
        assert!(unsafe { st_check_list(pointers.as_ptr(), path.as_ptr(), whole) }, "{name}");
    }
}

#[test]
#[ignore = "requires installed offline ru-en and ru-ko models"]
fn pears_reorder_replace_and_reopen() {
    unsafe extern "C" {
        fn st_check_translated_grid(text: *const u8, len: i32) -> bool;
    }
    let assert_layout = |value: &str| {
        // The probe consumes the byte range synchronously and keeps no pointer.
        assert!(unsafe { st_check_translated_grid(value.as_ptr(), value.len() as i32) });
    };
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut svc = cpu("ru-en");
    let skills = doc(include_str!("../../../samp-text/tests/fixtures/skills.utf8"));
    let cp = Document::new(
        include_bytes!("../../../samp-text/tests/fixtures/skills.cp1251"),
        Page::Cp1251,
        &[],
    )
    .unwrap();
    assert_eq!(skills.text(), cp.text());
    let first = finish(&mut svc, MENU, &skills);
    assert_ne!(first, skills.text());
    assert_eq!(doc(&first).columns(), skills.columns());
    assert_layout(skills.text());
    assert_layout(&first);
    let cold = svc.revision;
    assert_eq!(warm(&mut svc, MENU, &skills), first);

    // Reorder only occupied rows. Preserve empty rows, uneven widths and the
    // trailing tab. Change two initially equal values in different columns.
    let reorder = |text: &str| {
        let mut rows: Vec<_> = text.split('\n').collect();
        rows.swap(1, 7);
        rows.swap(3, 5);
        rows.join("\n")
            .replacen("3 [125]", "21 [99]", 1)
            .replacen("3 [125]", "5 [100]", 1)
    };
    let changed = doc(&reorder(skills.text()));
    let output = warm(&mut svc, MENU, &changed);
    assert_eq!(output, reorder(&first));
    assert_eq!(doc(&output).columns(), changed.columns());
    assert_layout(&output);
    assert_eq!(svc.revision, cold);
    let button = doc("Купить");
    let old = finish(&mut svc, MENU, &button);
    let before = svc.revision;
    assert_eq!(warm(&mut svc, MENU, &button), old);
    let replacement = doc("Продать");
    assert!(matches!(
        render(&replacement, &mut svc, MENU, false),
        Output::Pending
    ));
    let new = finish(&mut svc, MENU, &replacement);
    assert_ne!(new, old);
    assert_eq!(svc.revision, before + 1);
    assert_eq!(warm(&mut svc, MENU, &changed), output);

    // The same presentation slot can switch from a skills list to a shop.
    // The document alone determines which current cells the renderer receives.
    let shop = |balance: u32, price: u32| {
        doc(&format!(
            "Баланс\t{{00FF00}}{balance}$\r\nЦена\t{{FF0000}}{price}$"
        ))
    };
    let original = finish(&mut svc, MENU, &shop(99, 99));
    assert_ne!(original, output);
    let revised = warm(&mut svc, MENU, &shop(100, 21));
    assert!(revised.contains("\t{00FF00}100$\r\n") && revised.ends_with("\t{FF0000}21$"));
    assert!(!revised.contains("99$"));
    assert!(
        svc.cache
            .keys()
            .all(|key| !key.contains("99$") && !key.contains("100$"))
    );
    assert_eq!(warm(&mut svc, MENU, &skills), first);

    // Emulate changing the decoder with work still in flight. Its late
    // completion may retire the request but must never seed the next cache.
    let obsolete = doc("Открыть новый счёт");
    assert!(matches!(
        render(&obsolete, &mut svc, MENU, false),
        Output::Pending
    ));
    svc.reset_decoder();
    assert!(matches!(
        render(&cp, &mut svc, MENU, false),
        Output::Pending
    ));
    assert_eq!(finish(&mut svc, MENU, &cp), first);
    assert!(!svc.cache.contains_key(obsolete.text()));
    assert_eq!(svc.cache.len() as u64, cold);
    println!("Pears cold={cold} reopen=0 reorder=0 changed button=1");
    drop(svc);

    for pair in ["ru-en", "ru-ko"] {
        let mut fresh = cpu(pair);
        assert!(fresh.cache.is_empty());
        assert!(matches!(
            render(&button, &mut fresh, MENU, false),
            Output::Pending
        ));
        let value = finish(&mut fresh, MENU, &button);
        if pair == "ru-en" {
            assert_eq!(value, old);
        } else {
            assert!(value.chars().any(|c| ('가'..='힣').contains(&c)));
        }
        assert_eq!(fresh.revision, 1);
    }
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn gta_whole_label_replay() {
    use samp_text::{
        glyphs::{FontSession, SAN_LTD, Surface, encode_native},
        presentation::{Display, Field, Snapshot},
    };
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut service = cpu("ru-en");
    let mut display = Display::default();
    let mut fonts = FontSession::default();
    for (i, label) in ["ПОСЛЕДНЕЕ МЕСТО", "ОРГАНИ3АЦИЯ", "ЖИЛЬЕ", "СЕМЬЯ"].iter().enumerate() {
        let raw: Vec<_> = label.chars().map(|c| {
            SAN_LTD.letters.chars().position(|v| v == c)
                .map_or_else(|| u8::try_from(c).unwrap(), |index| SAN_LTD.codes[index])
        }).collect();
        let view = display.replace_russian(Snapshot {
            surface: Surface::TextDraw { font: 1 },
            field: Field::Global(i as u16),
            raw: &raw,
            page: Page::Cp1251,
            profile: None,
            until: None,
        }, &mut fonts).unwrap().unwrap();
        let doc = view.document();
        assert_eq!(doc.text(), label.replace('3', "З"));
        let result = finish(&mut service, 16, doc);
        assert!(service.cache.contains_key(doc.text()));
        let translated = encode_native(doc, &result, None, 800).unwrap();
        assert!(translated.is_ascii() && translated != raw);
    }
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn gta_shared_digit_reaches_model_as_one_word() {
    use samp_text::{
        glyphs::{FontSession, Surface, encode_native},
        presentation::{Display, Field, Snapshot},
    };
    let mut fonts = FontSession::default();
    let mut display = Display::default();
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut service = cpu("ru-en");
    for (raw, word) in [
        (b"OP\x82AH\x853A\x89\x85\x95 33".as_slice(), "ОРГАНИЗАЦИЯ"),
        (b"\x8cO\x87Y4EH\x85E 33", "ПОЛУЧЕНИЕ"),
        (b"\x8b\x916\x85PA\x86\x8fE 33", "ВЫБИРАЙТЕ"),
        (b"3AKP\x91\x8f\x92 33", "ЗАКРЫТЬ"),
        (b"K\x87\x944 33", "КЛЮЧ"),
        (b"6AHK 33", "БАНК"),
        (b"3A\x83A4A 33", "ЗАДАЧА"),
    ] {
        let view = display.replace_russian(Snapshot {
            surface: Surface::TextDraw { font: 1 },
            field: Field::Global(1),
            raw,
            page: Page::Cp1251,
            profile: None,
            until: None,
        }, &mut fonts).unwrap().unwrap();
        let doc = view.document();
        assert_eq!(doc.text(), format!("{word} 33"));
        let result = finish(&mut service, 16, doc);
        assert!(service.cache.contains_key(word));
        let encoded = encode_native(doc, &result, None, 800).unwrap();
        assert!(encoded.ends_with(b" 33"));
        if word == "ОРГАНИЗАЦИЯ" {
            assert_eq!(encoded, b"ORGANIZATION 33");
        }
    }
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn gta_fields_reuse_the_worker_and_reject_obsolete_readings() {
    use samp_text::{
        glyphs::{ONE_C, Profile, Reading, SAN_LTD, Surface},
        presentation::{Display, Field, Snapshot},
    };
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut service = cpu("ru-en");
    let mut display = Display::default();
    let raw = b"~r~\x8da\x9d~w~~n~~k~~PED_SPRINT~";
    let end = Instant::now() + Duration::from_secs(60);
    for (field, surface, source) in [
        (Field::Global(0), Surface::TextDraw { font: 1 }, 16),
        (Field::Personal(0), Surface::TextDraw { font: 2 }, 16),
        (Field::GameText(1), Surface::GameText, 32),
        (Field::MenuCell { row: 11, column: 1 }, Surface::Menu, 64),
    ] {
        let show = |profile| Snapshot {
            field,
            surface,
            raw,
            page: Page::Cp1251,
            profile,
            until: (surface == Surface::GameText).then_some(end),
        };
        let stale = display
            .replace(show(Some(ONE_C)), |_| Reading::Uncertain)
            .unwrap()
            .unwrap();
        let ticket = display
            .replace(show(Profile::select(true, None)), |candidate| {
                assert_eq!(candidate.bytes, 3..6);
                assert_eq!(candidate.mapped, Some("Чай"));
                candidate.russian_reading()
            })
            .unwrap()
            .unwrap();
        assert_eq!(ticket.document().raw(), raw);
        assert_eq!(ticket.document().text(), "~r~Чай~w~~n~~k~~PED_SPRINT~");
        assert!(!display.pending(&stale, Instant::now()));
        assert!(display.pending(&ticket, Instant::now()));
        let result = finish(&mut service, source, ticket.document());
        assert!(result.to_lowercase().contains("tea"), "{result}");
        assert!(result.ends_with("~w~~n~~k~~PED_SPRINT~"));
        assert!(!display.complete(&stale, result.clone(), Instant::now()));
        assert!(display.complete(&ticket, result.clone(), Instant::now()));
        assert_eq!(
            display.replacement(field, Instant::now(), |_| true),
            Some(result.as_str())
        );
        assert!(
            display
                .replacement(field, Instant::now(), |_| false)
                .is_none()
        );
    }
    assert_eq!(service.revision, 1);
    assert!(service.cache.contains_key("Чай"));
    let ambiguous = Snapshot {
        field: Field::Global(0),
        surface: Surface::TextDraw { font: 0 },
        raw: b"AAA",
        page: Page::Cp1251,
        profile: Some(SAN_LTD),
        until: None,
    };
    let literal = display
        .replace(ambiguous, |_| Reading::Uncertain)
        .unwrap()
        .unwrap();
    assert_eq!(warm(&mut service, 16, literal.document()), "AAA");
    assert_eq!(service.revision, 1);
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn changing_chat_fields_keep_full_context() {
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut svc = cpu("ru-en");
    let samples = [
        "Вы получили John Smith",
        "Вы получили John_Smith",
        "Вы получили moreveal",
        "Вы получили Alex",
        "Вы получили деревянную удочку",
        "Вы получили железную лопату",
        "Вы получили золотое кольцо",
        "Вы получили очень важное сообщение",
        "Вы передали John Smith 500$",
        "Вы передали moreveal 500$",
        "Вы передали moreveal 1500$",
        "Вы передали [ABC] Destroyer 3000$",
        "{FF0000}[Радио] Капитан John_Smith[152]: Всем собраться у участка!",
        "[Радио] Майор Жора[152]: Встреча: у ворот!",
        "Встреча: у ворот!",
        "[Связь] Майор Жора[152]: Встреча: у ворот!",
        "[Радио] [Радио]: 서울에서 만나요!",
        "Объявление: вход временно закрыт.",
        "{00CCFF}[Радио] Капитан John_Smith[152]: Всем собраться у участка!",
    ];
    let replay = |svc: &mut Service| {
        samples
            .iter()
            .map(|line| {
                let before = svc.revision;
                let value = finish(svc, 1, &doc(line));
                if *line == "Вы передали moreveal 1500$" {
                    assert_eq!(svc.revision, before);
                    assert!(value.ends_with("1500$"));
                } else if line.starts_with("{00CCFF}") {
                    assert!(value.starts_with("{00CCFF}"));
                } else {
                    assert!(svc.revision > before, "Skipped unseen text: {line}");
                }
                assert_eq!(warm(svc, 1, &doc(line)), value);
                value
            })
            .collect::<Vec<_>>()
    };
    let observed = replay(&mut svc);
    let calls = svc.revision;
    assert!(
        svc.cache
            .contains_key("\x1eВы получили\x1f деревянную удочку")
    );
    svc.reset_decoder();
    svc.structure = crate::structure::Observer::disabled();
    let control = replay(&mut svc);
    assert_eq!(observed, control);
    assert!(observed[0].ends_with("John Smith"));
    assert!(observed[1].ends_with("John_Smith"));
    for (input, value) in samples[4..8].iter().zip(&observed[4..8]) {
        assert!(
            !value.chars().any(|c| ('а'..='я').contains(&c)),
            "{input} => {value}"
        );
    }
    assert!(observed[12].contains("John_Smith[152]:"));
    assert!(observed[12].starts_with("{FF0000}["));
    assert!(!observed[12].contains("Радио"));
    assert!(!observed[12].contains("Капитан"));
    assert!(observed[13].contains("[152]:"));
    println!(
        "chat replay observed={calls} control={}",
        svc.revision - calls
    );
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn observer_rechecks_layout_after_reentry_and_profile_failures() {
    use crate::{preferences, view::MODES};
    use std::fs;
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut svc = cpu("ru-en");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/preview")
        .join(format!("observer-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let profile = (MODES.iter().position(|v| v.0 == "ru-en").unwrap(), 33);
    let a = Some("127.0.0.1:17777".parse().unwrap());
    let b = Some("127.0.0.1:17778".parse().unwrap());
    preferences::store(&root, a, profile.0, profile.1);
    let path = root.join("servers/127.0.0.1_17777/settings");
    let good = fs::read(&path).unwrap();
    // The observer has no profile file. Settings failures pause automatic
    // translation. Exercise the decoder separately as after manual recovery.
    let rows = [
        "Вы получили ключ", "Вы получили письмо", "Вы получили сообщение",
        "Вы получили\tсообщение", "Вы получили\nсообщение", "Вы получили сообщение",
    ];
    let mut reference = Vec::new();
    for pass in 0..6 {
        svc.reset_decoder();
        let current = match pass {
            1 => preferences::load(Some(&root), b, profile),
            3 => {
                fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
                preferences::load(Some(&root), a, profile)
            }
            4 => {
                let denied = root.join("player");
                assert!(preferences::save(&denied.join("settings"), "ignored").is_err());
                preferences::load(Some(&denied), a, profile)
            }
            5 => {
                fs::write(&path, &good).unwrap();
                svc.structure = crate::structure::Observer::disabled();
                preferences::load(Some(&root), a, profile)
            }
            _ => preferences::load(Some(&root), a, profile),
        };
        if pass == 1 {
            // A new server waits for language evidence without changing the master switch.
            assert_eq!(current.1 & (preferences::SOURCE | 16), preferences::LEARNING);
            assert!(!crate::compat::Features::session(1, false).select(current.0, current.1).active);
        } else if matches!(pass, 3 | 4) {
            assert_ne!(current.1 & 16, 0);
        } else {
            assert_eq!(current, profile);
        }
        let mut results = Vec::new();
        for (index, line) in rows.iter().enumerate() {
            let body = doc(line);
            if index == 0 {
                assert_eq!(svc.plan_boundary(MENU, &body), None);
            }
            results.push(finish(&mut svc, MENU, &body));
        }
        assert_eq!(results[2], results[5]);
        if pass == 0 {
            reference = results;
        } else {
            assert_eq!(results, reference);
        }
    }
    assert_eq!(fs::read(&path).unwrap(), good);
    assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn timer_price_score_replay() {
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut svc = cpu("ru-en");
    let event = |seconds: usize| {
        let currency = if seconds.is_multiple_of(2) {
            "$"
        } else {
            "€"
        };
        let price = if seconds.is_multiple_of(2) { 99 } else { 100 };
        let suffix = format!(
            "{:02}:{:02}\t{{FF0000}}{price}{currency}\t{{00FF00}}{price}:{seconds}",
            seconds / 60,
            seconds % 60
        );
        (doc(&format!("До старта {suffix}")), suffix)
    };
    let (initial, stamp) = event(60);
    assert!(finish(&mut svc, LABEL, &initial).ends_with(&stamp));
    let events: Vec<_> = (0..60).rev().map(event).collect();
    let mut expected = Vec::new();
    let mut times = Vec::new();
    let before = svc.revision;
    let bytes = svc.cache.payload();
    for (body, suffix) in &events {
        let now = Instant::now();
        let value = warm(&mut svc, LABEL, body);
        times.push(now.elapsed());
        assert!(value.ends_with(suffix), "{value}");
        expected.push(value);
    }
    assert_eq!(before, svc.revision);
    assert_eq!(bytes, svc.cache.payload());
    times.sort_unstable();
    let hot = times[56];
    times.clear();
    let mut submissions = Vec::new();
    let mut peak = 0;
    for ((body, _), reference) in events.iter().zip(&expected) {
        svc.reset_decoder();
        let now = Instant::now();
        assert!(matches!(render(body, &mut svc, LABEL, false), Output::Pending));
        submissions.push(now.elapsed());
        let value = finish(&mut svc, LABEL, body);
        times.push(now.elapsed());
        peak = peak.max(svc.cache.payload());
        assert_eq!(&value, reference);
    }
    times.sort_unstable();
    assert_eq!(svc.revision - before, 60);
    submissions.sort_unstable();
    println!(
        "timer replay warm=0 control=60 mismatches=0 hot p95={hot:?} submit p95={:?} control ready p95={:?} payload warm={bytes} control={peak} bytes",
        submissions[56], times[56]
    );

    // A plausible but damaged value must not escape through a cached lookup.
    let key = svc.cache.keys().next().unwrap().clone();
    assert_eq!(svc.cache.len(), 1);
    svc.cache.damage(&key);
    assert!(svc.cache.get(&key).is_none());
    let last = &events.last().unwrap().0;
    assert!(matches!(render(last, &mut svc, LABEL, false), Output::Pending));
    assert_eq!(&finish(&mut svc, LABEL, last), expected.last().unwrap());
    assert_eq!(svc.cache.len(), 1);
    assert_eq!(svc.revision - before, 61);
    let before = svc.revision;

    // Same visible structure with changed wording must issue a new request.
    let change = doc("До финиша 00:01");
    assert!(matches!(
        render(&change, &mut svc, LABEL, false),
        Output::Pending
    ));
    let current = doc("До финиша 00:00");
    let result = finish(&mut svc, LABEL, &current);
    assert!(result.ends_with("00:00") && !result.contains("00:01"));
    assert_eq!(svc.revision - before, 1);

    // A count inside a clause can affect agreement. Each unseen value
    // must reach the decoder in context even after a long timer replay.
    for count in ["1", "2", "5", "21"] {
        let line = doc(&format!("Заказ на {count} новых автомобилей отменён"));
        let before = svc.revision;
        let value = finish(&mut svc, LABEL, &line);
        assert!(svc.revision > before);
        assert!(
            value.split_whitespace().any(|word| word == count),
            "{value}"
        );
        assert_eq!(warm(&mut svc, LABEL, &line), value);
    }
}

#[test]
#[ignore = "requires installed offline ru-en and ru-ko models"]
fn chat_history_replays_original_across_routes() {
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let row = crate::client::Row {
        slot: 99,
        prefix: Vec::new(),
        body: "Где можно арендовать машину?".as_bytes().to_vec(),
        prefix_color: 0,
        color: BASE,
        stamp: 1,
    };
    let original = row.clone();
    let body = doc(std::str::from_utf8(&row.body).unwrap());
    let source = crate::view::decoded(&row, &body, None);
    let mut results = Vec::new();
    for pair in ["ru-en", "ru-ko", "ru-en"] {
        let mut service = cpu(pair);
        finish(&mut service, 1, &body);
        let result = crate::view::decoded(&row, &body, Some(&mut service));
        assert_ne!(result, source);
        results.push(result);
        assert_eq!(crate::view::decoded(&row, &body, None), source);
        assert_eq!(row, original);
    }
    assert_ne!(results[0], results[1]);
    assert_eq!(results[0], results[2]);
}
