//! Real offline CPU model checks. No native dialog, selection or network calls.
use crate::{
    pipeline::{Output, render},
    service::{MODEL_FIXTURE, Service},
};
use samp_text::{Document, Page};
use std::time::{Duration, Instant};

const MENU: u8 = 2;
const LABEL: u8 = 8;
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

fn finish(svc: &mut Service, surface: u8, body: &Document) -> String {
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

fn warm(svc: &mut Service, surface: u8, body: &Document) -> String {
    let before = svc.revision;
    let value = render(body, svc, surface, false)
        .tagged(BASE)
        .expect("one render pass");
    assert!(svc.available() && svc.revision == before);
    value
}

#[test]
#[ignore = "requires installed offline ru-en and ru-ko models"]
fn pears_reorder_replace_and_reopen() {
    let _guard = MODEL_FIXTURE.lock().unwrap();
    let mut svc = cpu("ru-en");
    let skills = doc(include_str!("../../samp-text/tests/fixtures/skills.utf8"));
    let cp = Document::new(
        include_bytes!("../../samp-text/tests/fixtures/skills.cp1251"),
        Page::Cp1251,
        &[],
    )
    .unwrap();
    assert_eq!(skills.text(), cp.text());
    let first = finish(&mut svc, MENU, &skills);
    assert_ne!(first, skills.text());
    assert_eq!(doc(&first).columns(), skills.columns());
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
    let footprint = |s: &Service| {
        s.cache
            .iter()
            .map(|(k, v)| k.len() + v.len())
            .sum::<usize>()
    };
    let bytes = footprint(&svc);
    for (body, suffix) in &events {
        let now = Instant::now();
        let value = warm(&mut svc, LABEL, body);
        times.push(now.elapsed());
        assert!(value.ends_with(suffix), "{value}");
        expected.push(value);
    }
    assert_eq!(before, svc.revision);
    assert_eq!(bytes, footprint(&svc));
    times.sort_unstable();
    let hot = times[56];
    times.clear();
    for ((body, _), reference) in events.iter().zip(&expected) {
        svc.reset_decoder();
        let now = Instant::now();
        let value = finish(&mut svc, LABEL, body);
        times.push(now.elapsed());
        assert_eq!(&value, reference);
    }
    times.sort_unstable();
    assert_eq!(svc.revision - before, 60);
    println!(
        "timer replay warm=0 control=60 render p95={hot:?} control p95={:?} cache payload={bytes} bytes",
        times[56]
    );

    // Same visible structure with changed wording must issue a new request.
    let change = doc("До финиша 00:01");
    assert!(matches!(
        render(&change, &mut svc, LABEL, false),
        Output::Pending
    ));
    let current = doc("До финиша 00:00");
    let result = finish(&mut svc, LABEL, &current);
    assert!(result.ends_with("00:00") && !result.contains("00:01"));
    assert_eq!(svc.revision - before, 61);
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
