use super::process::BIN;
use sha2::{Digest, Sha256};
use super::*;
pub(crate) fn ready_llm(surface: u16) -> (Service, Receiver<(String, bool, bool)>, mpsc::Sender<String>) {
    let (mut service, requests, replies) = ready_service(false);
    service.remote = Some(2);
    service.selected = surface;
    let route = crate::contract::Route {
        profile: crate::contract::Profile::preset(2),
        pair: "es-ru".into(), probe: false, catalog: false, cpu: false, fallback: None,
    };
    service.memory_route = memory_fingerprint(&route.pair, false, false, Some(&route));
    service.llm = batch::Queue::new(&route);
    (service, requests, replies)
}

pub(crate) fn ready_service(
    shared: bool,
) -> (
    Service,
    Receiver<(String, bool, bool)>,
    mpsc::Sender<String>,
) {
    let (tx, requests) = mpsc::sync_channel(4);
    let (replies, rx) = mpsc::channel();
    let service = Service {
        languages: ("", ""),
        memory_route: memory_fingerprint("es-ru", false, shared, None),
        memory_answer: String::new(),
        local_tickets: Default::default(),
        llm: None,
        cpu: None,
        fresh: false,
        field: None,
        admitted: 0,
        hub_owner: false,
        local_unavailable: false,
        path_errors: Default::default(),
        paths: Default::default(),
        selected: 0,
        local_fallback: false,
        shared,
        remote: None,
        report: None,
        retry_at: None,
        reverse: false,
        beam_search: false,
        progress: Arc::new(AtomicU32::new(0)),
        tx,
        preview: Arc::new(std::sync::Mutex::new(None)),
        rx,
        job: Some(Arc::new(Job::new().unwrap())),
        watch: Default::default(),
        restart: None,
        retry: Default::default(),
        ready: true,
        failed: Default::default(),
        cache: Default::default(),
        history: Default::default(),
        revision: 0,
        structure: Default::default(),
        boundaries: Default::default(),
        pending: None,
        obsolete: false,
        started: Instant::now(),
    };
    (service, requests, replies)
}

#[test]
fn compatible_models_share_the_same_translation_contract() {
    let cpu = memory_fingerprint("es-ru", false, false, None);
    assert_ne!(cpu, [0; 32]);
    assert_ne!(cpu, memory_fingerprint("ru-es", false, false, None));
    assert_eq!(cpu, memory_fingerprint("es-ru", true, false, None));
    assert_eq!(cpu, memory_fingerprint("es-ru", false, true, None));
    assert_eq!(memory_fingerprint("xx-ru", false, false, None), [0; 32]);

    let packs = "es-en m a\nes-en v b\nen-ru m c\nen-ru v d\n";
    let pivot = cpu_revision("es-ru", packs).unwrap();
    let direct = cpu_revision("en-ru", packs).unwrap();
    let first = packs.replace("es-en m a", "es-en m z");
    let second = packs.replace("en-ru v d", "en-ru v z");
    assert_ne!(cpu_revision("es-ru", &first).unwrap(), pivot);
    assert_ne!(cpu_revision("es-ru", &second).unwrap(), pivot);
    assert_eq!(cpu_revision("en-ru", &first).unwrap(), direct);
    assert!(cpu_revision("es-ru", "es-en m a\nes-en v b").is_none());
}

#[test]
fn provider_and_model_changes_keep_answers_scoped_to_the_pair() {
    use crate::contract::{Profile, Route};
    let mut route = Route {
        profile: Profile::preset(10),
        pair: "es-ru".into(),
        probe: false,
        catalog: false,
        cpu: false,
        fallback: None,
    };
    let digest = |route: &Route| memory_fingerprint(&route.pair, false, false, Some(route));
    route.profile.model = "model".into();
    route.profile.url = "https://example.invalid/v1".into();
    let original = digest(&route);
    assert_ne!(original, [0; 32]);
    assert_eq!(original, memory_fingerprint("es-ru", false, false, None));
    route.profile.key = "rotated".into();
    route.profile.url.push('/');
    assert_eq!(original, digest(&route));
    let mut changed = route.clone();
    changed.profile.model.push('2');
    assert_eq!(original, digest(&changed));
    changed = route.clone();
    changed.profile.url.push('2');
    assert_eq!(original, digest(&changed));
    changed = route.clone();
    changed.pair = "ru-es".into();
    assert_ne!(original, digest(&changed));
    changed = route.clone();
    changed.profile.id = 7;
    assert_eq!(original, digest(&changed));
    route.fallback = Some(Profile::preset(1));
    assert_eq!(digest(&route), [0; 32]);
    route.fallback = None;
    route.cpu = true;
    assert_eq!(digest(&route), [0; 32]);
}

#[test]
fn gpu_styles_share_only_the_exact_final_pair() {
    let (mut service, requests, replies) = ready_service(true);
    let first = "\x1eОдин \x1fдва три";
    service.request(first);
    assert_eq!(requests.try_recv().unwrap(), (first.into(), false, false));
    replies.send("1:Two three \x1f0:one.".into()).unwrap();
    assert!(service.poll());
    let plain = "Один два три";
    service.request(plain);
    assert_eq!(service.cache[plain], "Two three one.");
    assert!(requests.try_recv().is_err());
    let second = "\x1eОдин два \x1fтри";
    service.request(second);
    assert_eq!(
        requests.try_recv().unwrap(),
        (format!("{second}\tTwo three one."), false, false)
    );
    replies.send("1:Three \x1f0:two one.".into()).unwrap();
    assert!(service.poll() && service.failed.contains(second));
    assert_eq!(service.cache[plain], "Two three one.");
    service.reset_decoder();
    service.request(first);
    assert_eq!(requests.try_recv().unwrap().0, first);
    replies.send("32:One two three.".into()).unwrap();
    assert!(service.poll() && !service.failed.contains(first));
    assert_eq!(service.cache[plain], "One two three.");
}

#[test]
fn exact_answer_is_shared_by_surfaces_while_another_query_is_busy() {
    let (mut service, requests, replies) = ready_service(false);
    let document =
        samp_text::Document::new("Добрый день.".as_bytes(), samp_text::Page::Utf8, &[])
            .unwrap();
    assert!(matches!(
        crate::pipeline::render(&document, &mut service, 1, false),
        crate::pipeline::Output::Pending
    ));
    assert!(requests.try_recv().is_ok());
    replies.send("Good afternoon.".to_owned()).unwrap();
    assert!(service.poll());
    service.pending = Some("A different request".into());
    for source in 1..=8 {
        let answer = crate::pipeline::render(&document, &mut service, source, false);
        let crate::pipeline::Output::Final(parts) = answer else {
            panic!("Cached answer missing for source {source}")
        };
        assert_eq!(
            parts.into_iter().map(|part| part.text).collect::<String>(),
            "Good afternoon."
        );
    }
    assert!(requests.try_recv().is_err());
}

fn cell(n: usize) -> String {
    let letter =
        |i: usize| char::from(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"[i % 52]);
    format!("{}{}", letter(n / 52), letter(n))
}

#[test]
fn chat_history_does_not_resubmit_evicted_fragments() {
    use crate::{client::Row, view::decoded};
    use samp_text::{Document, Page};
    let (mut service, requests, replies) = ready_service(false);
    // A refresh visits all 100 rows after every reply. Eleven different
    // cells per row exceed the fragment LRU even with very short answers.
    let rows: Vec<_> = (0..100)
        .map(|slot| {
            let body = (0..11)
                .map(|col| cell(slot as usize * 11 + col))
                .collect::<Vec<_>>()
                .join("|");
            let doc = Document::new(body.as_bytes(), Page::Utf8, &[]).unwrap();
            let row = Row {
                slot,
                stamp: 1,
                prefix: vec![],
                prefix_color: 0,
                body: body.into_bytes(),
                color: 0xffffff,
            };
            (row, doc)
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    loop {
        let mut completed = 0;
        for (row, doc) in rows.iter().rev() {
            let line = decoded(row, doc, Some(&mut service));
            if line.0.iter().filter(|(_, s)| s == "Translated").count() == 11 {
                completed += 1;
            }
        }
        let Ok((key, _, _)) = requests.try_recv() else {
            assert_eq!(completed, rows.len());
            break;
        };
        assert!(
            seen.insert(key),
            "duplicate request after {} unique keys",
            seen.len()
        );
        replies.send("Translated".into()).unwrap();
        assert!(service.poll());
    }
    assert_eq!(seen.len(), 1100);
    assert!(service.cache.len() <= ANSWER_COUNT);
    let (row, doc) = &rows[99];
    let mut changed = row.clone();
    changed.color = 0xff00ff;
    changed.prefix = b"New".to_vec();
    let line = decoded(&changed, doc, Some(&mut service));
    assert_eq!(line.0[0].1, "New");
    assert_eq!(line.0[2], (changed.color, "Translated".into()));
    assert!(requests.try_recv().is_err());
    let protected = Document::new(rows[0].1.raw(), Page::Utf8, &["AA"]).unwrap();
    let line = decoded(&rows[0].0, &protected, Some(&mut service));
    assert_eq!(line.0[0].1, "AA");
    assert!(requests.try_recv().is_err());
    service.reset_decoder();
    assert_eq!(
        decoded(row, doc, Some(&mut service)),
        decoded(row, doc, None)
    );
    assert!(requests.try_recv().is_ok());
}

#[test]
fn oversized_table_cannot_cycle_through_the_fragment_cache() {
    use crate::pipeline::{Output, render};
    use samp_text::{Document, Page};
    let (mut service, requests, _) = ready_service(false);
    let mut table = (0..=ANSWER_COUNT).map(cell).collect::<Vec<_>>();
    let doc = Document::new(table.join("|").as_bytes(), Page::Utf8, &[]).unwrap();
    assert!(matches!(
        render(&doc, &mut service, 2, false),
        Output::Failed
    ));
    assert!(requests.try_recv().is_err());
    table[ANSWER_COUNT] = table[0].clone();
    let doc = Document::new(table.join("|").as_bytes(), Page::Utf8, &[]).unwrap();
    assert!(matches!(
        render(&doc, &mut service, 2, false),
        Output::Pending
    ));
    assert_eq!(requests.try_recv().unwrap().0, "AA");
}

#[test]
fn answer_cache_bounds_bytes_and_keeps_recent_hits() {
    let mut answers = Answers::default();
    for index in 0..ANSWER_COUNT {
        answers.insert(format!("key-{index}"), "value".into());
    }
    assert_eq!(answers.get("key-0").map(String::as_str), Some("value"));
    let removed = answers.insert("new".into(), "value".into());
    assert_eq!(removed, vec!["key-1"]);
    assert!(answers.get("key-0").is_some());
    assert!(answers.len() <= ANSWER_COUNT);
    for index in 0..200 {
        answers.insert(format!("large-{index}"), "x".repeat(16384));
    }
    assert!(answers.charged_bytes() <= ANSWER_BYTES);
    assert!(answers.len() < ANSWER_COUNT);
    answers.insert("oversized".into(), "x".repeat(ANSWER_BYTES + 1));
    assert!(answers.get("oversized").is_none());
    assert!(answers.charged_bytes() <= ANSWER_BYTES);
}

#[test]
fn cleanup_preserves_current_busy_and_unverified_files() {
    let root = std::env::temp_dir().join(format!("samp-clean-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let worker = |bytes: &[u8]| {
        let hash = format!("{:x}", Sha256::digest(bytes));
        let path = root.join(format!("runtime-{}.exe", &hash[..16]));
        fs::write(&path, bytes).unwrap();
        path
    };
    let current = worker(b"MZcurrent");
    let old = worker(b"MZold");
    let busy = worker(b"MZbusy");
    let unrelated = worker(b"data");
    let damaged = worker(b"MZother");
    fs::write(&damaged, b"MZchanged").unwrap();
    let lock = fs::File::open(&busy).unwrap();
    cleanup_workers(&root, &current);
    assert!(!old.exists());
    assert!(busy.exists());
    drop(lock);
    cleanup_workers(&root, &current);
    assert!(!busy.exists());
    for path in [current, unrelated, damaged] {
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(root).unwrap();
}
#[test]
fn interrupted_worker_extraction() {
    let root = std::env::temp_dir().join(format!(
        "samp-unpack-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(BIN, 8 << 20).unwrap();
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let path = root.join(format!("runtime-{}.exe", &hash[..16]));
    let stale = path.with_extension(format!("{}.0.tmp", std::process::id()));
    fs::write(&stale, b"stale").unwrap();
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| assert_eq!(unpack(&root).as_ref(), Some(&path)));
        }
    });
    assert_eq!(fs::read(&stale).unwrap(), b"stale");
    let modified = path.metadata().unwrap().modified().unwrap();
    assert_eq!(unpack(&root).as_ref(), Some(&path));
    assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
    fs::write(&path, b"damaged").unwrap();
    assert_eq!(unpack(&root).as_ref(), Some(&path));
    assert!(fs::read(&path).unwrap() == bytes);
    assert!(unpack(&path).is_none());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(unpack(&root).is_none());
    fs::remove_dir(&path).unwrap();
    fs::remove_file(stale).unwrap();
    fs::remove_dir(root).unwrap();
}
#[test]
fn lexical_digits_do_not_authorize_unrelated_numbers() {
    for value in ["12월", "오늘 12월.", "3D"] {
        assert!(valid_translation(value));
    }
    for value in [
        "",
        "  ",
        "broken\nresponse",
        "12월 500",
        "500$",
        "pay 100",
        "{FFFFFF}12월",
        "/pay",
        "12월\t",
    ] {
        assert!(!valid_translation(value));
    }
}
#[test]
#[ignore = "requires the embedded release worker and test models"]
fn notification_colors() {
    use crate::{client::Row, view::line};
    use samp_text::Page;
    let _models = MODEL_FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mut s = Service::installed(root, "ru-en").unwrap();
    let original = include_str!("../../../../samp-text/tests/fixtures/notification.utf8");
    for (page, blue, gold) in [
        (Page::Utf8, 0x0088ff, 0xffcc66),
        (Page::Cp1251, 0x5511cc, 0x22bb33),
    ] {
        let input = original
            .replace("{0088FF}", &format!("{{{blue:06X}}}"))
            .replace("{0088ff}", &format!("{{{blue:06x}}}"))
            .replace("{ffcc66}", &format!("{{{gold:06x}}}"));
        let row = Row {
            body: page.encode_display(&input, 144).unwrap(),
            prefix: vec![],
            color: 0xaaaaaa,
            prefix_color: 0,
            stamp: 1,
            slot: 0,
        };
        let before = s.revision;
        let start = Instant::now();
        let parts = loop {
            assert!(s.poll() && start.elapsed().as_secs() < 10);
            let parts = line(&row, page, &[], Some(&mut s)).0;
            if parts.iter().any(|(_, v)| v.contains("unread")) {
                break parts;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        println!("notification {parts:x?}");
        assert_eq!(
            parts.iter().map(|(_, v)| v.as_str()).collect::<String>(),
            "You have 2 unread notifications [ Y >> SMS ]"
        );
        for (color, part) in &parts {
            if part.trim().is_empty() {
                continue;
            }
            let expected = if part.contains("You have") || part.contains("unread") {
                blue
            } else {
                gold
            };
            assert_eq!(*color, expected, "{part}");
        }
        if page == Page::Cp1251 {
            assert_eq!(s.revision, before);
        }
    }
}
#[test]
#[ignore = "requires the embedded release worker and test models"]
fn offline_routes_and_exit() {
    let _models = MODEL_FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    for (pair, text) in [
        ("en-ru", "Where is the airport?"),
        ("ro-en", "Unde este aeroportul?"),
        ("en-ro", "Where is the airport?"),
        ("pt-en", "Onde fica o aeroporto?"),
        ("en-pt", "Where is the airport?"),
        ("ru-en", "Где можно арендовать машину?"),
        ("en-ko", "Where is the airport?"),
        ("ru-ko", "Где аэропорт?"),
        ("uk-ru", "Де можна орендувати машину?"),
        ("ru-uk", "Где находится вокзал?"),
        ("ko-en", "공항에서 만나요"),
        ("ko-ru", "공항에서 만나요"),
    ] {
        let mut s = Service::launch(root.clone(), pair, false).unwrap();
        for _ in 0..18000 {
            assert!(s.poll(), "{pair}");
            s.request(text);
            if s.cache.contains_key(text) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let out = &s.cache[text];
        println!("{pair} {out}");
        assert_ne!(out, text);
        assert!(out.to_lowercase().contains(match pair {
            "ro-en" | "pt-en" => "airport",
            "en-pt" => "aeroporto",
            "en-ro" => "aeroport",
            "ru-en" => "car",
            "en-ko" | "ru-ko" => "공항",
            "uk-ru" => "аренд",
            "ru-uk" => "станц",
            "ko-en" => "airport",
            _ => "аэропорт",
        }));
        if pair == "ru-en" {
            use crate::{client::Row, pipeline::render, view::line};
            use samp_text::{Document, Page};
            let render = |text: &str, s: &mut Service| {
                let doc = Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
                for _ in 0..500 {
                    assert!(s.poll());
                    if let Some(result) = render(&doc, s, 2, false).tagged(0xffffff) {
                        return result;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                panic!("timeout");
            };
            for (input, expected) in [
                ("Я {FF0000}не{FFFFFF} согласен", "disagree"),
                ("Я {FF0000}с тобой{FFFFFF} согласен", "with you"),
            ] {
                let doc = Document::new(input.as_bytes(), Page::Utf8, &[]).unwrap();
                let mut highlight = String::new();
                for _ in 0..500 {
                    assert!(s.poll());
                    if let crate::pipeline::Output::Final(runs) =
                        crate::pipeline::render(&doc, &mut s, 1, false)
                    {
                        highlight = runs
                            .iter()
                            .filter(|p| p.color == Some(0xff0000))
                            .map(|p| p.text.as_str())
                            .collect();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert_eq!(highlight.trim(), expected);
                let revision = s.revision;
                let result = render(input, &mut s);
                assert!(result.contains("{FF0000}") && result.contains(expected));
                let table = render(&format!("{input}\t\t99$\r\n{input}"), &mut s);
                assert!(table.contains("\t\t99$\r\n"));
                assert_eq!(table.matches(expected).count(), 2);
                assert_eq!(revision, s.revision);
            }
            let first = render("{FF0000}До старта 00:45\t$125\nСчёт 1:1", &mut s);
            let before = s.revision;
            let second = render("{FF0000}До старта 00:44\t$9999\nСчёт 1:2", &mut s);
            assert!(first.contains("00:45\t$125\n"));
            assert!(
                second.starts_with("{FF0000}")
                    && second.contains("00:44\t$9999\n")
                    && second.ends_with("1:2")
            );
            assert_eq!(before, s.revision);
            for tick in (0..60).rev() {
                let timer = format!("{{FF0000}}До старта 00:{tick:02}");
                assert!(render(&timer, &mut s).ends_with(&format!("00:{tick:02}")));
            }
            assert_eq!(before, s.revision, "timer fragments must be warm");
            let table = "Услуга\t\tЦена\r\nТакси\t\t{AA1100}99$";
            let menu = render(table, &mut s);
            let before = s.revision;
            assert_eq!(render(table, &mut s), menu);
            let changed = render("Услуга\t\tЦена\r\nТакси\t\t{AA1100}100$", &mut s);
            assert!(changed.ends_with("\t\t{AA1100}100$"));
            assert_eq!(s.revision, before);
            let plain = "Поступило новое сообщение";
            let padded = format!("{plain} ");
            let make = |text: &str| Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
            for tail in ["письмо", "уведомление", "сообщение"] {
                s.structure
                    .observe(2, &make(&format!("Поступило новое {tail}")));
            }
            assert_eq!(s.plan_boundary(2, &make(&padded)), None);
            assert!(!s.boundaries.contains_key(&padded));
            let offset = "Поступило новое".len();
            s.boundaries.insert(plain.to_owned(), (2, offset));
            assert_eq!(s.plan_boundary(1, &make(plain)), None);
            assert_eq!(s.plan_boundary(2, &make(plain)), Some(offset));
            // A stale offset in a multibyte character must not reach
            // the worker. The full sentence remains translatable.
            s.boundaries.insert(plain.to_owned(), (2, 1));
            assert_eq!(s.plan_boundary(2, &make(plain)), None);
            assert!(!s.boundaries.contains_key(plain));
            let answer = render(plain, &mut s);
            assert_ne!(answer, plain);
            assert_eq!(render(plain, &mut s), answer);
            let skills = include_str!("../../../../samp-text/tests/fixtures/skills.utf8");
            let table = render(skills, &mut s);
            let before = s.revision;
            assert_eq!(render(skills, &mut s), table);
            let columns = |text: &str| {
                Document::new(text.as_bytes(), Page::Utf8, &[])
                    .unwrap()
                    .columns()
            };
            assert_eq!(columns(skills), columns(&table));
            let revised = skills.replace("3 [125]", "21 [100]");
            assert_eq!(render(&revised, &mut s).matches("21 [100]").count(), 4);
            assert_eq!(before, s.revision);
            let rp = "[Радио] Капитан John_Smith[152]: Всем собраться у участка!";
            let result = render(rp, &mut s);
            assert!(result.contains("John_Smith[152]"));
            let row = Row {
                body: rp.as_bytes().to_vec(),
                prefix: vec![],
                color: 0xffffff,
                stamp: 0,
                prefix_color: 0,
                slot: 0,
            };
            let before = s.revision;
            let chat: String = line(&row, Page::Utf8, &[], Some(&mut s))
                .0
                .into_iter()
                .map(|(_, x)| x)
                .collect();
            assert_eq!(chat, result);
            assert!(s.pending.is_none());
            assert_eq!(before, s.revision);
        }
        if pair == "ru-ko" {
            use crate::{client::Row, view::line};
            let row=Row{body:samp_text::Page::Cp1251.encode_display("{00BFFF}Привет, {FFFFFF}Desire_Messier! Сегодня {FFAA00}25 декабря 2026",255).unwrap(),prefix:vec![],color:0xffffff,stamp:0,prefix_color:0,slot:0};
            let mut runs = Vec::new();
            for _ in 0..400 {
                assert!(s.poll());
                runs = line(&row, samp_text::Page::Cp1251, &[], Some(&mut s)).0;
                if s.pending.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let display: String = runs.iter().map(|(_, x)| x.as_str()).collect();
            println!("R3 KO {display}");
            assert!(display.contains("Desire_Messier") && display.contains("오늘"));
            let date: String = runs
                .iter()
                .filter(|(color, _)| *color == 0xffaa00)
                .map(|(_, x)| x.as_str())
                .collect();
            assert_eq!(date, "25 12월 2026");
            assert!(!display.chars().any(|c| ('А'..='я').contains(&c)));
        }
        if pair == "en-ru" {
            for (n, form) in [(1, "билет"), (2, "билета"), (5, "билетов"), (21, "билет")]
            {
                let source = format!("I need {n} tickets");
                let doc =
                    samp_text::Document::new(source.as_bytes(), samp_text::Page::Utf8, &[])
                        .unwrap();
                let before = s.revision;
                let start = Instant::now();
                let result = loop {
                    assert!(s.poll() && start.elapsed().as_secs() < 8);
                    if let Some(value) =
                        crate::pipeline::render(&doc, &mut s, 1, false).tagged(0)
                    {
                        break value;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                };
                assert!(result.ends_with(&format!("{n} {form}")), "{result}");
                let highlighted = format!("{{FF0000}}I need {{00FF00}}{n}{{0000FF}} tickets");
                let styled = samp_text::Document::new(
                    highlighted.as_bytes(),
                    samp_text::Page::Utf8,
                    &[],
                )
                .unwrap();
                let output = crate::pipeline::render(&styled, &mut s, 2, false)
                    .tagged(0)
                    .unwrap();
                assert!(
                    output.contains(&format!("{{00FF00}} {n}{{0000FF}}")),
                    "{output}"
                );
                let draft = crate::pipeline::render(&doc, &mut s, 0, true);
                assert_eq!(draft.tagged(0).unwrap(), result);
                let crate::pipeline::Output::Final(parts) = draft else {
                    panic!("missing final draft")
                };
                assert_eq!(
                    parts
                        .iter()
                        .filter(|p| p.kind == samp_text::Kind::Number)
                        .count(),
                    1
                );
                assert_eq!(s.revision, before + 1);
            }
            for source in ["Where are you?", "- Where are you?"] {
                for _ in 0..400 {
                    assert!(s.poll());
                    s.request(source);
                    if s.cache.contains_key(source) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                let out = &s.cache[source];
                assert!(out.contains("ты"));
                assert_eq!(out.starts_with(['-', '–', '—']), source.starts_with('-'));
                println!("{source} => {out}");
            }
        }
        if pair == "ru-en" {
            use crate::{client::Row, view::line};
            let row=Row{body:"{EF9800}Обучение: {FFFFFF}нажмите Y, откройте телефон и выберите Контакты >> Макс >> Позвонить. Desire_Messier! Сегодня 25 декабря 2026 /donate {FFAA00}[ Y >> Квесты ]".as_bytes().to_vec(),prefix:vec![],color:0xffffff,stamp:0,prefix_color:0,slot:0};
            let mut out = String::new();
            for _ in 0..400 {
                assert!(s.poll());
                out = line(&row, samp_text::Page::Utf8, &[], Some(&mut s))
                    .0
                    .into_iter()
                    .map(|(_, x)| x)
                    .collect();
                if s.pending.is_none() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            println!("R3 sample {out}");
            assert!(
                out.contains("Desire_Messier")
                    && out.contains("[ Y >> Quests ]")
                    && out.contains("/donate")
                    && !out.chars().any(|c| ('А'..='я').contains(&c))
            );
        }
        if pair == "en-ru" {
            let key = "Can we meet near the station?";
            s.request(key);
            assert!(s.pending.is_some());
            s.reset_decoder();
            assert!(s.draft(key).is_none());
            let start = Instant::now();
            while !s.available() {
                assert!(s.poll() && start.elapsed().as_secs() < 10);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(s.cache.is_empty() && s.failed.is_empty());
        }
        drop(s);
    }
}
