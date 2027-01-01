use super::*;
pub(crate) static FIXTURE: Mutex<()> = Mutex::new(());
fn host(input: &[u8], out: &mut [u8], base: u32) -> usize {
    unsafe {
        chat_presentation(
            1,
            input.as_ptr(),
            input.len() as u32,
            out.as_mut_ptr(),
            out.len() as u32,
            base,
        ) as usize
    }
}

#[test]
fn renderer_price_glyph_survives_with_a_legacy_server_code_page() {
    use crate::pipeline::{Answer, Engine};
    struct Translate;
    impl Engine for Translate {
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "Стоимость:");
            Answer::Final("Cost:")
        }
    }
    let source = "\u{f23b} Стоимость: {90EE90}{90EE90}\u{1fc22}1.000";
    assert!(Page::Cp1251.encode_display(source, 4096).is_err());
    for kind in [Surface::Chat, Surface::Utf8Label, Surface::Utf8Bubble] {
        let doc = kind.document(source.as_bytes(), Page::Cp1251).unwrap();
        let shown = render(&doc, &mut Translate, kind.route(), false)
            .tagged(0xffffff).unwrap();
        assert_eq!(shown, "\u{f23b} Cost: {90EE90}{90EE90}\u{1fc22}1.000");
    }
}

#[test]
fn host_chat_contract() {
    use crate::pipeline::Part;
    use samp_text::Kind;
    let _lock = FIXTURE.lock().unwrap();
    let body = "안녕하세요".as_bytes();
    let mut buf = [0xac; 128];
    configure(2, 0);
    assert_eq!(host(body, &mut buf, 0), 0);
    assert!(QUEUE.lock().unwrap().pending.is_empty());
    configure(1, 0);
    for bad in [b"".as_slice(), b"\xff", b"word\0other", &[b'x'; 4097]] {
        assert_eq!(host(bad, &mut buf, 0), 0);
    }
    assert_eq!(host(body, &mut buf[..1], 0), 0);
    assert!(QUEUE.lock().unwrap().pending.is_empty());
    for _ in 0..3 {
        assert_eq!(host(body, &mut buf, 0), 0);
    }
    {
        let mut queue = QUEUE.lock().unwrap();
        assert_eq!(queue.pending.len(), 1);
        assert_eq!(queue.pending[0].kind, Surface::Chat);
        assert_eq!(host(body, &mut buf, 0), 0); // render callback must not wait
        queue.observe(Surface::Dialog, body, Instant::now());
        assert_eq!(queue.pending.front().unwrap().kind, Surface::Dialog);
        queue.complete(
            Surface::Dialog,
            body.to_vec(),
            Ready::Text("different".into()),
        );
    }
    assert_eq!(host(body, &mut buf, 0), 0);
    let value = || {
        Output::Final(vec![
            Part {
                kind: Kind::Text,
                color: Some(0xff0000),
                text: "Добрый".into(),
            },
            Part {
                kind: Kind::Text,
                color: None,
                text: " день".into(),
            },
        ])
    };
    let work = QUEUE.lock().unwrap().front_work().unwrap();
    publish(value(), work.clone());
    let expected = "{FF0000}Добрый{123456} день";
    assert_eq!(host(body, &mut buf[..expected.len()], 0x123456), 0);
    assert_eq!(buf, [0xac; 128]);
    let n = host(body, &mut buf[..expected.len() + 1], 0xdd123456);
    assert_eq!(&buf[..n], expected.as_bytes());
    assert_eq!(buf[n], 0);
    assert_eq!(buf[n + 1], 0xac);
    let n = host(body, &mut buf, 0x987654);
    assert_eq!(&buf[..n], "{FF0000}Добрый{987654} день".as_bytes());
    invalidate_translations();
    publish(value(), work);
    assert_eq!(host(body, &mut buf, 0), 0);
    configure(0, 0);
}

#[test]
#[ignore = "requires installed offline ru-en and ru-ko CPU models"]
fn host_chat_utf8_on_legacy_connection() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mut buf = [0; 512];
    let body = "Где можно арендовать машину?".as_bytes();
    let mut results = Vec::new();
    for pair in ["ru-en", "ru-ko", "ru-en"] {
        let mode = crate::view::MODES.iter().position(|m| m.0 == pair).unwrap();
        let mut worker = Service::installed(root.clone(), pair).unwrap();
        let mut router = crate::language::Router::default();
        let mut reverse = None;
        configure(1, 0);
        // The previous target must never flash during a route change.
        assert_eq!(host(body, &mut buf, 0x333333), 0);
        let start = Instant::now();
        let translated = loop {
            assert!(worker.poll() && start.elapsed() < Duration::from_secs(30));
            let n = host(body, &mut buf, 0x333333);
            if n > 0 {
                break std::str::from_utf8(&buf[..n]).unwrap().to_owned();
            }
            tick(
                Page::Cp1251,
                mode,
                Some(&mut worker),
                &root,
                &mut reverse,
                &mut router,
            );
            router.poll();
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_ne!(translated.as_bytes(), body);
        assert_eq!(worker.revision, 1);
        // Repeated rows after scrolling may have different base colors.
        for base in [0x123456, 0x333333, 0xffffff] {
            let n = host(body, &mut buf, base);
            assert_eq!(&buf[..n], translated.as_bytes());
        }
        assert!(worker.available() && QUEUE.lock().unwrap().pending.is_empty());
        results.push(translated);
        configure(0, 0);
        assert_eq!(host(body, &mut buf, 0x333333), 0);
        assert!(QUEUE.lock().unwrap().pending.is_empty());
    }
    assert!(results[0].contains("car"));
    assert_ne!(results[0], results[1]);
    assert_eq!(results[0], results[2]);
}

#[test]
#[ignore = "requires installed offline ru-en and en-ru models"]
fn shared_admission_preserves_revisions_and_reuses_one_decoded_request() {
    use crate::{gta, language::Router, scheduler::{Cycle, Scheduler}};
    use samp_text::{glyphs::Surface as Display, presentation::Field};
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mode = crate::view::MODES.iter().position(|m| m.0 == "ru-en").unwrap();
    let mut worker = Service::installed(root.clone(), "ru-en").unwrap();
    let mut reverse = Some(Reverse::shared(Service::installed(root.clone(), "en-ru").unwrap()));
    let mut router = Router::default();
    let mut display = gta::Worker::default();
    let mut scheduler = Scheduler::default();
    let cold = Instant::now();
    let back = reverse.as_mut().unwrap().inner();
    while !worker.ready || !back.ready {
        assert!(worker.poll() && back.poll() && cold.elapsed().as_secs() < 60);
        std::thread::sleep(Duration::from_millis(2));
    }
    configure(15 | 256, 0);
    gta::configure(true, false);
    let plain = "Чай";
    let encoded = Page::Cp1251.encode_chat(plain, 32).unwrap();
    let history = Document::new(&encoded, Page::Cp1251, &[]).unwrap();
    let surfaces = [Surface::Dialog, Surface::Chat, Surface::Bubble, Surface::Label];
    let raw = |kind| if kind == Surface::Chat { plain.as_bytes() } else { encoded.as_slice() };
    let draw = |out: &mut [u8]| gta::replacement(
        Field::Global(0), Display::TextDraw { font: 1 }, 1,
        &[141, 97, 157], None, out,
    );
    let mut out = [0; 32];
    assert!(!draw(&mut out));
    let draft = b"Where is the airport?";
    assert!(unsafe { outgoing(draft.as_ptr(), draft.len() as u32) });
    let start = Instant::now();
    loop {
        assert!(worker.poll() && start.elapsed().as_secs() < 20);
        let mut q = QUEUE.lock().unwrap();
        let ready = surfaces.map(|kind| q.presentation(kind, raw(kind), 0xffffff));
        let sent = q.reply.clone();
        drop(q);
        let mut previous = None;
        Cycle {
            page: Page::Cp1251, mode, root: &root, service: Some(&mut worker),
            router: &mut router, reverse: &mut reverse, display: Some(&mut display),
        }.dispatch(&mut scheduler, |svc, _| {
            previous = render(&history, svc.unwrap(), 1, false).tagged(0xffffff);
        });
        if draw(&mut out) && ready.iter().all(Option::is_some)
            && let (Some(answer), Some(reply)) = (previous, sent)
        {
            assert!(answer.eq_ignore_ascii_case("tea"));
            assert!(ready.iter().flatten().all(|v| v == &answer));
            assert_eq!(&out[..3], answer.as_bytes());
            assert_eq!(worker.revision, 1);
            assert!(reply.contains("аэропорт"));
            assert_eq!(reverse.as_mut().unwrap().inner().revision, 1);
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    invalidate_translations();
    assert!(!draw(&mut out));
    assert!(surfaces.iter().all(|&kind| QUEUE.lock().unwrap().result(kind, raw(kind)).is_none()));
    gta::configure(false, false);
    configure(0, 0);
}

#[test]
#[ignore = "requires the embedded release worker and test models"]
fn pool_under_chat_load() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mut service = Service::launch(root.clone(), "ru-en", false).unwrap();
    let mode = crate::view::MODES
        .iter()
        .position(|m| m.0 == "ru-en")
        .unwrap();
    let mut reverse = None;
    let mut router = crate::language::Router::default();
    let strings: Vec<_> = include_str!("../../../../../bench/rp.tsv")
        .lines()
        .chain(include_str!("../../../../../bench/unseen.tsv").lines())
        .map(|line| line.split_once('\t').unwrap().0)
        .collect();
    configure(8, 3);
    let lines = &strings[..40];
    let visible = lines.last().unwrap().as_bytes();
    let nearest = lines[38].as_bytes();
    {
        let mut q = QUEUE.lock().unwrap();
        q.labels.eye = Some(([0.; 3], Instant::now()));
        for (id, text) in lines.iter().enumerate() {
            q.sample(id, Some(text.as_bytes()));
            if id < 39 {
                q.labels.rank(id, Some([(39 - id) as f32, 0., 0.]));
            }
        }
    }
    let cold = Instant::now();
    while !service.ready {
        assert!(service.poll() && cold.elapsed().as_secs() < 180);
        std::thread::sleep(Duration::from_millis(5));
    }
    let start = Instant::now();
    let mut visible_at = None;
    let mut nearest_at = None;
    let mut chat = 40;
    let mut chat_since = start;
    let mut chat_times = Vec::new();
    let mut tick_times = Vec::new();
    let mut completions = Vec::new();
    let mut scheduler = crate::scheduler::Scheduler::default();
    loop {
        let now = Instant::now();
        assert!(service.poll() && start.elapsed().as_secs() < 60);
        {
            let mut q = QUEUE.lock().unwrap();
            q.labels.eye = Some(([0.; 3], now));
            if visible_at.is_none() {
                q.observe(Surface::Label, visible, now);
            }
        }
        crate::scheduler::Cycle {
            page: Page::Utf8, mode, root: &root, service: Some(&mut service),
            router: &mut router, reverse: &mut reverse, display: None,
        }.dispatch(&mut scheduler, |worker, _| {
            let worker = worker.unwrap();
            if chat < strings.len() {
                let key = strings[chat];
                worker.request(key);
                if worker.cache.contains_key(key) {
                    chat_times.push(chat_since.elapsed().as_micros());
                    chat_since = Instant::now();
                    chat += 1;
                }
            }
        });
        tick_times.push(now.elapsed().as_micros());
        let q = QUEUE.lock().unwrap();
        if q.labels.get(visible).is_some() {
            visible_at.get_or_insert(start.elapsed());
        }
        if q.labels.get(nearest).is_some() {
            nearest_at.get_or_insert(start.elapsed());
        }
        let count = lines
            .iter()
            .filter(|s| q.labels.get(s.as_bytes()).is_some())
            .count();
        if count > completions.len() {
            completions.resize(count, start.elapsed());
        }
        if count == lines.len() && chat == strings.len() {
            for line in lines {
                assert!(matches!(
                    q.labels.get(line.as_bytes()),
                    Some(Ready::Text(_))
                ));
            }
            break;
        }
        drop(q);
        std::thread::sleep(Duration::from_millis(8));
    }
    let before = service.revision;
    println!(
        "40 labels and 20 chat messages: first={}ms visible={}ms nearest={}ms last={}ms worker completions={before}",
        completions[0].as_millis(),
        visible_at.unwrap().as_millis(),
        nearest_at.unwrap().as_millis(),
        completions.last().unwrap().as_millis()
    );
    assert!(visible_at.unwrap() < *completions.last().unwrap());
    assert!(nearest_at.unwrap() < *completions.last().unwrap());
    assert_eq!(before, strings.len() as u64);
    chat_times.sort_unstable();
    tick_times.sort_unstable();
    println!(
        "pool load chat service p95={}us worker tick p95={}us",
        chat_times[(chat_times.len() * 95).div_ceil(100) - 1],
        tick_times[(tick_times.len() * 95).div_ceil(100) - 1]
    );
    let mut buf = [0; 8192];
    for line in lines {
        assert_ne!(
            unsafe {
                surface_text(
                    3,
                    8,
                    line.as_ptr(),
                    line.len() as u32,
                    buf.as_mut_ptr(),
                    8192,
                    0xffffff,
                )
            },
            0
        );
    }
    assert!(QUEUE.lock().unwrap().pending.is_empty());
    configure(8, 3);
    assert!(
        QUEUE
            .lock()
            .unwrap()
            .result(Surface::Label, visible)
            .is_none()
    );
}
#[test]
#[ignore = "requires the embedded release worker and test models"]
fn reconnect_discards_in_flight_dialog_and_draft() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mode = crate::view::MODES
        .iter()
        .position(|m| m.0 == "ru-en")
        .unwrap();
    let window = "Выберите действие".as_bytes();
    let draft = b"Where is the airport?";
    let read = || {
        let mut buffer = [0u8; 1024];
        unsafe { outgoing_result(buffer.as_mut_ptr(), buffer.len() as u32) }
    };
    let mut previous = None;
    for session in 0..2 {
        configure(2 | 256, 3);
        let mut worker = Service::launch(root.clone(), "ru-en", false).unwrap();
        let mut reverse = Some(Reverse::shared(
            Service::launch(root.clone(), "en-ru", false).unwrap(),
        ));
        let mut router = crate::language::Router::default();
        let start = Instant::now();
        let back = reverse.as_mut().unwrap().inner();
        while !worker.ready || !back.ready {
            assert!(worker.poll() && back.poll() && start.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(read(), 0);
        QUEUE
            .lock()
            .unwrap()
            .observe(Surface::Dialog, window, Instant::now());
        if let Some(epoch) = previous {
            let mut stale = QUEUE.lock().unwrap().front_work().unwrap();
            stale.epoch = epoch;
            publish(Output::Failed, stale);
            let q = QUEUE.lock().unwrap();
            assert!(q.result(Surface::Dialog, window).is_none());
            assert_eq!(q.pending.len(), 1);
        }
        assert!(unsafe { outgoing(draft.as_ptr(), draft.len() as u32) });
        tick(
            Page::Utf8,
            mode,
            Some(&mut worker),
            &root,
            &mut reverse,
            &mut router,
        );
        assert!(!worker.available() && !reverse.as_mut().unwrap().inner().available());
        if session == 0 {
            previous = Some(translation_epoch());
            configure(0, 3);
            assert_eq!(read(), 0);
            continue;
        }
        // Hold both deliveries for longer than the draw subscription.
        // Change the editor while the previous revision is still in flight.
        let latest = b"Where is the station?";
        assert!(unsafe { outgoing(latest.as_ptr(), latest.len() as u32) });
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(read(), 0);
        assert!(QUEUE.lock().unwrap().next(Instant::now()).is_none());
        let resumed = Instant::now();
        loop {
            assert!(worker.poll() && resumed.elapsed().as_secs() < 30);
            QUEUE
                .lock()
                .unwrap()
                .observe(Surface::Dialog, window, Instant::now());
            tick(
                Page::Utf8,
                mode,
                Some(&mut worker),
                &root,
                &mut reverse,
                &mut router,
            );
            if read() == 1
                && matches!(
                    QUEUE.lock().unwrap().result(Surface::Dialog, window),
                    Some(Ready::Text(_))
                )
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(worker.revision, 1);
        let back = reverse.as_mut().unwrap().inner();
        assert_eq!(back.revision, 2);
        let q = QUEUE.lock().unwrap();
        assert_eq!(q.reply.as_ref(), back.cache.get("Where is the station?"));
        assert_ne!(q.reply.as_ref(), back.cache.get("Where is the airport?"));
        drop(q);
        invalidate_translations();
        assert_eq!(read(), 0);
    }
    configure(0, 0);
}

#[test]
#[ignore = "requires the embedded release worker and test models"]
fn announcement_burst() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let docs: Vec<_> = include_str!("../../../../../bench/rp.tsv")
        .lines()
        .take(30)
        .map(|line| {
            Document::new(line.split_once('\t').unwrap().0.as_bytes(), Page::Utf8, &[]).unwrap()
        })
        .collect();
    assert_eq!(docs.len(), 30);
    for priority in [false, true] {
        configure(2 | 4 | 256, 3);
        let mut worker = Service::launch(root.clone(), "ru-en", false).unwrap();
        let mut reverse = Some(Reverse::shared(
            Service::launch(root.clone(), "en-ru", false).unwrap(),
        ));
        let mut router = crate::language::Router::default();
        let mode = crate::view::MODES
            .iter()
            .position(|m| m.0 == "ru-en")
            .unwrap();
        let cold = Instant::now();
        let back = reverse.as_mut().unwrap().inner();
        while !worker.ready || !back.ready {
            assert!(worker.poll() && back.poll() && cold.elapsed().as_secs() < 180);
            std::thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        let mut done = vec![None; docs.len()];
        let mut first = None;
        let mut final_at = None;
        let mut dialog = None;
        let mut bubble = None;
        let mut fallback = 0;
        let input = b"Where is the airport?";
        let window = "Выберите действие".as_bytes();
        let speech = "Я уже в пути.".as_bytes();
        assert!(unsafe { outgoing(input.as_ptr(), input.len() as u32) });
        let mut costs = Vec::new();
        while done.contains(&None) || dialog.is_none() || bubble.is_none() || final_at.is_none()
        {
            let t = Instant::now();
            assert!(worker.poll() && t.duration_since(start).as_secs() < 60);
            {
                let mut q = QUEUE.lock().unwrap();
                if dialog.is_none() {
                    q.observe(Surface::Dialog, window, t);
                }
                if bubble.is_none() {
                    q.observe(Surface::Bubble, speech, t);
                }
            }
            // Compare FIFO admission after the same 30 entries against the session order.
            if priority || !done.contains(&None) {
                tick(
                    Page::Utf8,
                    mode,
                    Some(&mut worker),
                    &root,
                    &mut reverse,
                    &mut router,
                );
            }
            for (i, doc) in docs.iter().enumerate() {
                if done[i].is_some() {
                    continue;
                }
                match render(doc, &mut worker, 1, false) {
                    Output::Pending => continue,
                    Output::Failed => fallback += 1,
                    _ => {}
                }
                done[i] = Some(start.elapsed().as_millis());
            }
            let q = QUEUE.lock().unwrap();
            let elapsed = start.elapsed().as_millis();
            if q.reply.is_some() || q.preview.is_some() {
                first.get_or_insert(elapsed);
            }
            if let Some(reply) = &q.reply {
                assert!(!reply.is_empty());
                final_at.get_or_insert(elapsed);
            }
            if let Some(value) = q.result(Surface::Dialog, window) {
                assert!(matches!(value, Ready::Text(_)));
                dialog.get_or_insert(elapsed);
            }
            if let Some(value) = q.result(Surface::Bubble, speech) {
                assert!(matches!(value, Ready::Text(_)));
                bubble.get_or_insert(elapsed);
            }
            drop(q);
            costs.push(t.elapsed().as_micros());
            std::thread::sleep(Duration::from_millis(16));
        }
        costs.sort_unstable();
        done.sort_unstable();
        println!(
            "burst priority={priority} cold={}ms first={}ms final={}ms dialog={}ms bubble={}ms chat_p95={}ms fallback={fallback} tick_p95={}us",
            start.duration_since(cold).as_millis(),
            first.unwrap(),
            final_at.unwrap(),
            dialog.unwrap(),
            bubble.unwrap(),
            done[28].unwrap(),
            costs[costs.len() * 95 / 100]
        );
        if priority {
            assert!(dialog < done[28] && bubble < done[28]);
        }
    }
    configure(0, 0);
}
#[test]
#[ignore = "release microbenchmark, not a game frame"]
fn repeated_draw_cost() {
    let mut q = Queue::default();
    let mut samples = Vec::new();
    for _ in 0..10000 {
        let start = Instant::now();
        for id in 0..32u8 {
            q.observe(Surface::Label, &[id; 64], start);
        }
        samples.push(start.elapsed().as_nanos());
    }
    samples.sort_unstable();
    println!("32 draw observations p95 {} ns", samples[9500]);
    assert_eq!(q.pending.len(), 32);
}
#[test]
fn visible_speech_precedes_chat_without_evicting_the_dialog() {
    let mut q = Queue::default();
    let now = Instant::now();
    for id in 0..31 {
        q.observe(Surface::Chat, &[id], now);
    }
    q.observe(Surface::Dialog, b"dialog", now);
    q.observe(Surface::Bubble, b"speech", now);
    assert_eq!(q.pending.len(), 32);
    assert_eq!(q.next(now).unwrap().as_ref(), b"dialog");
    q.complete(
        Surface::Dialog,
        b"dialog".to_vec(),
        Ready::Text("ready".into()),
    );
    assert_eq!(q.next(now).unwrap().as_ref(), b"speech");
    q.complete(
        Surface::Bubble,
        b"speech".to_vec(),
        Ready::Text("ready".into()),
    );
    for (index, job) in q.pending.iter().enumerate() {
        assert_eq!(job.kind, Surface::Chat);
        assert_eq!(job.raw.as_ref(), [index as u8]);
    }
}

#[test]
fn saturated_slow_queue_serves_dialog_speech_and_old_chat() {
    let mut q = Queue::default();
    let start = Instant::now();
    for frame in 0..=5 {
        let now = start + Duration::from_millis(frame * 500);
        for id in 0..32 {
            q.observe(Surface::Chat, &[id], now);
        }
    }
    let now = start + Duration::from_millis(2500);
    q.observe(Surface::Dialog, b"window", now);
    q.observe(Surface::Bubble, b"speech", now);
    assert_eq!(q.pending.len(), 32);
    for (kind, expected) in [
        (Surface::Chat, &[0u8][..]),
        (Surface::Dialog, b"window"),
        (Surface::Chat, &[1]),
        (Surface::Bubble, b"speech"),
    ] {
        for _ in 0..20 {
            assert_eq!(q.next(now).as_deref(), Some(expected));
        }
        assert_eq!(q.pending.front().unwrap().kind, kind);
        q.complete(kind, expected.to_vec(), Ready::Text("ready".into()));
    }
    assert_eq!(q.pending.len(), 28);
    for (i, job) in q.pending.iter().enumerate() {
        assert_eq!(job.kind, Surface::Chat);
        assert_eq!(job.raw.as_ref(), [(i + 2) as u8]);
    }
}

#[test]
fn thirty_changing_labels_do_not_displace_current_speech() {
    let mut q = Queue::default();
    let start = Instant::now();
    for frame in 0..60 {
        let now = start + Duration::from_millis(frame * 100);
        for id in 0..30 {
            let raw = format!("Countdown {id} {}", 60 - frame);
            q.sample(id, Some(raw.as_bytes()));
            q.observe(Surface::Label, raw.as_bytes(), now);
        }
        q.observe(Surface::Bubble, b"speech", now);
        q.observe(Surface::Dialog, b"window", now);
        assert_eq!(q.pending.len(), 32);
        assert_eq!(q.next(now).unwrap().as_ref(), b"window");
        q.complete(Surface::Dialog, b"window".to_vec(), Ready::Text("ok".into()));
        assert_eq!(q.next(now).unwrap().as_ref(), b"speech");
        q.complete(Surface::Bubble, b"speech".to_vec(), Ready::Text("ok".into()));
    }
    for id in 0..30 {
        q.sample(id, None);
    }
    assert!(q.pending.is_empty());
    assert!(q.labels.next(false).is_none());
}

#[test]
fn countdown_first_draw_uses_current_bytes_even_during_queue_contention() {
    use crate::pipeline::{Answer, Engine};
    struct Clock;
    impl Engine for Clock {
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "До старта");
            Answer::Final("Starts in")
        }
        fn alignment(&self) -> crate::pipeline::Alignment {
            crate::pipeline::Alignment::ColorsAndIntegers
        }
    }
    let _lock = FIXTURE.lock().unwrap();
    let draw = |text: &str| {
        let bytes = Page::Cp1251.encode_display(text, 128).unwrap();
        let mut out = [0; 256];
        let n = unsafe {
            surface_text(0, 8, bytes.as_ptr(), bytes.len() as u32, out.as_mut_ptr(), 256, 0xffffff)
        };
        (n & 0x7fff_ffff != 0).then(|| out[..(n & 0x7fff_ffff) as usize].to_vec())
    };
    configure(8, 0);
    let seed = "{FFAA00}До старта 01:00";
    let _ = draw(seed);
    let task = QUEUE.lock().unwrap().front_work().unwrap();
    let doc = Document::new(&task.raw, Page::Cp1251, &[]).unwrap();
    assert!(render_dynamic(&doc, &mut Clock, task));
    {
        // Before the next pool scan, including a busy worker queue.
        let _busy = QUEUE.lock().unwrap();
        assert_eq!(draw("{FFAA00}До старта 00:59").as_deref(), Some(&b"{FFAA00}Starts in 00:59"[..]));
    }
    assert_eq!(draw("{CCAA00}До старта 00:58").as_deref(), Some(&b"{CCAA00}Starts in 00:58"[..]));
    assert!(QUEUE.lock().unwrap().pending.is_empty());
    let _ = draw("{CCAA00}До старта 5 минут");
    let _ = draw("{CCAA00}До финиша 00:57");
    assert_eq!(QUEUE.lock().unwrap().pending.len(), 2);
    invalidate_translations();
    let _ = draw(seed);
    assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
    configure(0, 0);
}

#[test]
#[ignore = "requires installed offline pt-en model"]
fn live_delivery_reuses_fields_across_irregular_updates() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    configure(2 | 8 | OBJECT_TEXT, 3);
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mut service = Service::installed(root, "pt-en").unwrap();
    let start = Instant::now();
    let seed = b"Entrega\nDistancia: 898 metros";
    for kind in [Surface::Label, Surface::Dialog, Surface::Material] {
        let first = loop {
            assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
            let mut q = QUEUE.lock().unwrap();
            if let Some(value) = q.cached_presentation(kind, seed, 0) { break value; }
            let task = q.front_work().unwrap();
            drop(q);
            run_surface(Page::Utf8, &mut service, task);
            std::thread::sleep(Duration::from_millis(2));
        };
        assert!(first.contains("898") && !first.contains("Entrega"));
        let before = (service.admitted, service.revision);
        for (delay, value) in [(0, "879"), (1, "857"), (0, "597"), (80, "569"), (0, "569"), (0, "2,75")] {
            std::thread::sleep(Duration::from_millis(delay));
            let raw = format!("Entrega\nDistancia: {value} metros");
            let mut q = QUEUE.lock().unwrap();
            assert_eq!(q.cached_presentation(kind, raw.as_bytes(), 0), Some(first.replace("898", value)));
            assert!(q.pending.is_empty());
        }
        assert!(service.poll() && !service.busy());
        assert_eq!(before, (service.admitted, service.revision));
    }
    configure(0, 0);
}

#[test]
#[ignore = "requires installed offline ru-en model"]
fn thirty_live_clocks_keep_current_fields_without_new_requests() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mut service = Service::installed(root, "ru-en").unwrap();
    let start = Instant::now();
    let seed = Document::new("До старта 01:00".as_bytes(), Page::Utf8, &[]).unwrap();
    let first = loop {
        assert!(service.poll() && start.elapsed() < Duration::from_secs(60));
        if let Some(value) = render(&seed, &mut service, 8, false).tagged(0xffffff) {
            break value;
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    let prefix = first.strip_suffix("01:00").unwrap();
    assert_ne!(prefix, "До старта ");
    let revision = service.revision;
    let mut timings = Vec::new();
    let mut passes = 0;
    let mut draws = Vec::new();
    configure(8, 3);
    for seconds in (0..60).rev() {
        let rows: Vec<_> = (0..30).map(|id| {
            let suffix = format!("00:{seconds:02}\t{{FF0000}}{id}:{{00FF00}}{seconds}");
            (format!("До старта {suffix}"), format!("{prefix}{suffix}"))
        }).collect();
        {
            let mut q = QUEUE.lock().unwrap();
            for (id, (text, expected)) in rows.iter().enumerate() {
                if seconds % 10 == 0 {
                    q.sample(id, None);
                }
                q.sample(id, Some(text.as_bytes()));
                let draw = Instant::now();
                let shown = q.presentation(Surface::Label, text.as_bytes(), 0xffffff);
                if seconds == 59 {
                    assert!(shown.is_none());
                } else {
                    draws.push(draw.elapsed());
                    assert_eq!(shown.as_ref(), Some(expected), "first draw of a new value");
                }
            }
            assert_eq!(q.pending.len(), if seconds == 59 { rows.len() } else { 0 });
        }
        let budget = if seconds == 59 { 30 } else { 0 };
        for _ in 0..budget {
            let tick = Instant::now();
            labels_tick(Page::Utf8, Some(&mut service));
            timings.push(tick.elapsed());
            passes += 1;
            assert!(service.available() && service.revision == revision);
            if QUEUE.lock().unwrap().pending.is_empty() {
                break;
            }
        }
        let mut q = QUEUE.lock().unwrap();
        assert!(q.pending.is_empty());
        assert!(q.labels.next(false).is_none());
        for (text, expected) in &rows {
            assert_eq!(q.presentation(Surface::Label, text.as_bytes(), 0xffffff).as_ref(), Some(expected));
        }
    }
    timings.sort_unstable();
    draws.sort_unstable();
    assert_eq!(draws.len(), 30 * 59);
    assert_eq!(service.revision, revision);
    println!("warm clock first draws={} fallbacks=0 p95={:?}", draws.len(), draws[(draws.len()*95).div_ceil(100)-1]);
    println!("30 live labels x 60 updates, model requests=0, passes={passes}, worker pass p95={:?}", timings[(timings.len()*95).div_ceil(100)-1]);
    configure(0, 0);
}

#[test]
fn a_reopened_surface_rejects_the_previous_subscription() {
    let _lock = FIXTURE.lock().unwrap();
    let now = Instant::now();
    for kind in [Surface::Dialog, Surface::Chat, Surface::Bubble, Surface::Label] {
        let mut q = Queue::default();
        q.observe(kind, b"same", now);
        let first = q.front_work().unwrap();
        q.observe(kind, b"same", now);
        assert!(Arc::ptr_eq(&first.raw, &q.front_work().unwrap().raw));
        q.observe(kind, b"same", now + Duration::from_secs(1));
        let second = q.front_work().unwrap();
        assert!(!Arc::ptr_eq(&first.raw, &second.raw));
        q.deliver(first, Ready::Text("old".into()));
        assert!(q.result(kind, b"same").is_none());
        assert_eq!(q.pending.len(), 1);
        q.deliver(second, Ready::Text("current".into()));
        assert!(matches!(q.result(kind, b"same"), Some(Ready::Text(v)) if v == "current"));
        assert!(q.pending.is_empty());
    }
}

#[test]
fn aging_promotes_visible_labels() {
    let mut q = Queue::default();
    let start = Instant::now();
    q.observe(Surface::Label, b"old", start);
    for n in 1..=5 {
        let now = start + Duration::from_millis(n * 500);
        q.observe(Surface::Label, b"old", now);
        q.observe(Surface::Dialog, b"dialog", now);
        let result = q.next(now).unwrap();
        assert_eq!(
            result.as_ref(),
            if n < 4 {
                b"dialog".as_slice()
            } else {
                b"old".as_slice()
            }
        );
    }
}
#[test]
fn label_values_follow_the_current_subscription() {
    let mut q = Queue {
        flags: Surface::Label as u32,
        ..Default::default()
    };
    let first = "До старта 01:00".as_bytes();
    let second = "До старта 00:59".as_bytes();
    q.sample(1, Some(first));
    q.sample(2, Some(first));
    q.sample(3, Some(second));
    let initial = q.labels.ticket(first).unwrap();
    q.sample(1, Some(second));
    // The outstanding reply still belongs to the second subscription.
    assert!(
        q.labels
            .complete(first, Some(&initial), Ready::Text("Start in 01:00".into()))
            .is_ok()
    );
    assert!(q.presentation(Surface::Label, second, 0).is_none());
    assert_eq!(
        q.presentation(Surface::Label, first, 0).unwrap(),
        "Start in 01:00"
    );
    let old = q.labels.ticket(second).unwrap();
    q.sample(1, None);
    q.sample(3, Some(first));
    q.sample(1, Some(second));
    assert!(
        q.labels
            .complete(second, Some(&old), Ready::Text("late".into()))
            .is_err()
    );
    assert!(q.presentation(Surface::Label, second, 0).is_none());
    let current = q.labels.ticket(second).unwrap();
    assert!(
        q.labels
            .complete(second, Some(&current), Ready::Text("Start in 00:59".into()))
            .is_ok()
    );
    assert_eq!(
        q.presentation(Surface::Label, second, 0).unwrap(),
        "Start in 00:59"
    );
}

#[test]
fn last_label_cancels_only_its_visible_work() {
    let mut q = Queue::default();
    let now = Instant::now();
    q.sample(9, Some(b"same"));
    q.sample(10, Some(b"same"));
    let ticket = q.labels.ticket(b"same").unwrap();
    q.observe(Surface::Label, b"same", now);
    q.observe(Surface::Bubble, b"same", now);
    q.sample(9, Some(b"changed"));
    assert_eq!(q.pending.len(), 2);
    q.sample(10, None);
    assert_eq!(q.pending.len(), 1);
    assert_eq!(q.pending[0].kind, Surface::Bubble);
    q.sample(10, Some(b"same"));
    assert!(
        q.labels
            .complete(b"same", Some(&ticket), Ready::Text("late".into()))
            .is_err()
    );
    assert!(q.result(Surface::Label, b"same").is_none());
}
#[test]
fn expired_queue_accepts_first_draw() {
    let mut q = Queue::default();
    let now = Instant::now();
    for n in 0..32u8 {
        q.observe(Surface::Dialog, &[n], now);
    }
    let later = now + Duration::from_secs(3);
    q.observe(Surface::Dialog, b"new", later);
    assert_eq!(q.next(later).unwrap().as_ref(), b"new");
    assert_eq!(q.pending.len(), 1);
}
#[test]
fn first_sweep_adopts_visible_result() {
    let mut q = Queue::default();
    q.complete(
        Surface::Label,
        b"line".to_vec(),
        Ready::Text("ready".into()),
    );
    q.sample(7, Some(b"line"));
    q.sample(8, Some(b"line"));
    assert!(q.labels.next(false).is_none());
    assert!(q.ready_order.is_empty());
    q.sample(7, None);
    assert!(q.result(Surface::Label, b"line").is_some());
    q.sample(8, None);
    assert!(q.result(Surface::Label, b"line").is_none());
}
#[test]
fn presentation_cache_is_scoped_to_source() {
    let mut q = Queue::default();
    for kind in [Surface::Dialog, Surface::Label, Surface::Bubble] {
        q.observe(kind, b"same", Instant::now());
    }
    q.complete(
        Surface::Bubble,
        b"same".to_vec(),
        Ready::Text("other route".into()),
    );
    assert_eq!(q.pending.len(), 2);
    assert!(q.result(Surface::Dialog, b"same").is_none());
    assert!(q.result(Surface::Label, b"same").is_none());
}
#[test]
fn consecutive_bubbles_use_each_native_byte_length() {
    let _lock = FIXTURE.lock().unwrap();
    configure(4, 3);
    // The native renderer can reuse one allocation. Its old suffix must
    // not enter the next request, even when a short message is a prefix.
    let mut source = [0xfe; 256];
    let mut output = [0xac; 256];
    let draw = |source: &[u8], len: usize, output: &mut [u8]| unsafe {
        surface_text(
            3, 4, source.as_ptr(), len as u32, output.as_mut_ptr(),
            output.len() as u32, 0xffffff,
        ) & 0x7fff_ffff
    };
    for (text, answer) in [
        ("Стой у ворот до приезда автобуса.", "Stay by the gate until the bus arrives."),
        ("Стой", "Stop"),
        ("잠깐만 기다려 주세요.", "Wait a moment."),
    ] {
        source[..text.len()].copy_from_slice(text.as_bytes());
        let before = source;
        let _ = draw(&source, text.len(), &mut output);
        {
            let mut q = QUEUE.lock().unwrap();
            let work = q.front_work().unwrap();
            assert_eq!(work.kind, Surface::Bubble);
            assert_eq!(work.raw.as_ref(), text.as_bytes());
            assert!(q.deliver(work, Ready::Text(answer.to_owned())));
            assert!(q.pending.is_empty());
        }
        output.fill(0xac);
        let n = draw(&source, text.len(), &mut output) as usize;
        assert_eq!(&output[..n], answer.as_bytes());
        assert_eq!(&output[n..n + 2], &[0, 0xac]);
        assert_eq!(source, before);
    }
    configure(0, 0);
}

#[test]
fn r3_label_draw_preserves_attachments_and_visibility_inputs() {
    let _lock = FIXTURE.lock().unwrap();
    const STRIDE: usize = 29;
    const NONE: u16 = u16::MAX;
    let mut pool = vec![0u8; labels::COUNT * (STRIDE + 4)];
    let mut strings = [[0u8; 128]; 3];
    let cases = [
        ("Player", "Passenger", 17u16, NONE, 0.25f32, 120.0f32, 1u8),
        ("Car", "Taxi", NONE, 92, 0.5, 80., 0),
        ("Stop", "Station", NONE, NONE, 40., 5., 1),
    ];
    for (id, &(text, _, player, vehicle, x, distance, walls)) in cases.iter().enumerate() {
        strings[id][..text.len()].copy_from_slice(text.as_bytes());
        let record = &mut pool[id * STRIDE..][..STRIDE];
        record[..4].copy_from_slice(&(strings[id].as_ptr() as usize).to_le_bytes());
        record[4..8].copy_from_slice(&0x80ccffeeu32.to_le_bytes());
        record[8..12].copy_from_slice(&x.to_le_bytes());
        record[20..24].copy_from_slice(&distance.to_le_bytes());
        record[24] = walls;
        record[25..27].copy_from_slice(&player.to_le_bytes());
        record[27..29].copy_from_slice(&vehicle.to_le_bytes());
        pool[STRIDE * labels::COUNT + id * 4] = 1;
    }
    let before = (pool.clone(), strings);
    configure(0, 3);
    sample_labels(pool.as_ptr() as usize);
    assert!(QUEUE.lock().unwrap().labels.next(false).is_none());
    configure(8, 3);
    QUEUE.lock().unwrap().labels.eye = Some(([0.; 3], Instant::now()));
    sample_labels(pool.as_ptr() as usize);
    {
        let mut q = QUEUE.lock().unwrap();
        // An attachment's small local offset is not a world distance.
        // Background translation never promotes an unseen label to a draw.
        assert!(q.pending.is_empty());
        q.labels.eye = Some(([0.; 3], Instant::now()));
        for id in [2, 0, 1] {
            let raw = q.labels.next(false).unwrap();
            assert_eq!(raw.as_ref(), cases[id].0.as_bytes());
            let work = Work {
                kind: Surface::Label, raw, epoch: translation_epoch(), pooled: true, view: None,
            };
            assert!(q.deliver(work, Ready::Text(cases[id].1.to_owned())));
        }
        assert!(q.labels.next(false).is_none() && q.pending.is_empty());
    }
    // Simulate only the two draws chosen by the client. The third label
    // is ready but outside its draw distance. There is no synthetic draw.
    for id in [0, 1] {
        let (text, answer, ..) = cases[id];
        let mut out = [0u8; 128];
        let n = unsafe {
            surface_text(3, 8, strings[id].as_ptr(), text.len() as u32,
                         out.as_mut_ptr(), out.len() as u32, 0x80ccffee)
        } & 0x7fff_ffff;
        assert_eq!(&out[..n as usize], answer.as_bytes());
    }
    assert_eq!(pool, before.0);
    assert_eq!(strings, before.1);
    configure(0, 0);
}

#[test]
fn subscribers_expire_independently() {
    let mut q = Queue::default();
    let now = Instant::now();
    q.observe(Surface::Bubble, b"same", now);
    q.observe(Surface::Label, b"same", now + Duration::from_millis(600));
    assert_eq!(q.next(now + Duration::from_millis(800)).unwrap().as_ref(), b"same");
    assert_eq!(q.pending.len(), 1);
    assert_eq!(q.pending[0].kind, Surface::Label);
}
#[test]
fn bubble_retries_only_on_draw_after_deadline() {
    let _lock = FIXTURE.lock().unwrap();
    configure(4, 3);
    let mut buf = [0; 128];
    let mut draw = || unsafe {
        surface_text(3, 4, b"speech".as_ptr(), 6, buf.as_mut_ptr(), 128, 0xffffff)
    };
    let complete = |value| {
        QUEUE
            .lock()
            .unwrap()
            .complete(Surface::Bubble, b"speech".to_vec(), value)
    };
    complete(Ready::RetryAt(Instant::now() + Duration::from_secs(30)));
    assert_eq!(draw(), 0);
    assert!(QUEUE.lock().unwrap().pending.is_empty());
    complete(Ready::RetryAt(Instant::now()));
    for _ in 0..4 {
        assert_eq!(draw(), 0);
    }
    assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
    complete(Ready::Text("ready".into()));
    assert_ne!(draw(), 0);
    {
        let q = QUEUE.lock().unwrap();
        assert_eq!(q.ready_order.len(), 1);
        assert!(q.pending.is_empty());
    }
    configure(0, 0);
}
#[test]
fn visible_work_and_eviction() {
    let mut q = Queue::default();
    let now = Instant::now();
    for n in 0..32 {
        q.observe(Surface::Label, &[n], now);
    }
    q.observe(Surface::Bubble, b"speech", now);
    let later = now + Duration::from_millis(500);
    q.observe(Surface::Dialog, b"dialog", later);
    q.observe(Surface::Bubble, b"speech", later);
    assert_eq!(q.pending.len(), 32);
    assert_eq!(q.next(later).unwrap().as_ref(), b"dialog");
    q.complete(
        Surface::Bubble,
        b"speech".to_vec(),
        Ready::Text(String::new()),
    );
    assert_eq!(q.next(later).unwrap().as_ref(), b"dialog");
    q.complete(
        Surface::Dialog,
        b"dialog".to_vec(),
        Ready::Text(String::new()),
    );
    assert!(q.next(now + Duration::from_secs(1)).is_none());
    for i in 0u32..crate::service::ANSWER_COUNT as u32 {
        q.complete(
            Surface::Dialog,
            i.to_le_bytes().to_vec(),
            Ready::Text("1".into()),
        );
    }
    assert_eq!(q.ready_order.len(), crate::service::ANSWER_COUNT);
    assert!(q.result(Surface::Bubble, b"speech").is_none());
    assert!(q.result(Surface::Dialog, &0u32.to_le_bytes()).is_some());
}
#[test]
fn dxut_preserves_foreign_original_without_translation() {
    let _lock = FIXTURE.lock().unwrap();
    for (page, codec, value) in [(0, Page::Cp1251, "Вход"), (2, Page::Cp949, "입구")] {
        configure(0, page);
        let raw = codec.encode_display(value, 32).unwrap();
        let mut out = [0xff; 32];
        let mut lookup = |cap| unsafe {
            surface_text(page, 0x102, raw.as_ptr(), raw.len() as u32, out.as_mut_ptr(), cap, 0xffffff)
        };
        assert_eq!(lookup(value.len() as u32), 0);
        let n = lookup(32) as usize;
        if local_page() == Some(codec) {
            assert_eq!(n, 0);
        } else {
            assert_eq!(&out[..n], value.as_bytes());
            assert_eq!(out[n], 0);
        }
        assert!(QUEUE.lock().unwrap().pending.is_empty());
    }
    configure(0, 0);
}

#[test]
fn dxut_waits_for_a_ready_dialog_row() {
    let _lock = FIXTURE.lock().unwrap();
    configure(2, 0);
    let mut out = [0; 32];
    let raw = b"Station";
    let lookup = |out: &mut [u8; 32]| unsafe {
        surface_text(0, 0x102, raw.as_ptr(), 7, out.as_mut_ptr(), 32, 0xffffff)
    };
    assert_eq!(lookup(&mut out), 0);
    let mut q = QUEUE.lock().unwrap();
    assert_eq!(q.pending.len(), 1);
    q.complete(Surface::Dialog, raw.to_vec(), Ready::Text("Gare".into()));
    drop(q);
    assert_eq!(lookup(&mut out), 4);
    assert_eq!(&out[..5], b"Gare\0");
    configure(0, 0);
    assert_eq!(lookup(&mut out), 0);
}

#[test]
fn closed_dialog_waits_for_a_slow_final_reply_and_sends_once() {
    unsafe extern "C" {
        fn st_check_delayed_reply(step: u32) -> bool;
    }
    let _lock = FIXTURE.lock().unwrap();
    configure(512, 3);
    assert!(unsafe { st_check_delayed_reply(0) });
    QUEUE.lock().unwrap().preview = Some("partial".to_owned());
    std::thread::sleep(Duration::from_millis(2050));
    assert!(unsafe { st_check_delayed_reply(1) });
    QUEUE.lock().unwrap().reply = Some("final".to_owned());
    assert!(unsafe { st_check_delayed_reply(2) });
    assert!(unsafe { st_check_delayed_reply(3) });
    invalidate_translations();
    configure(0, 0);
}

#[test]
fn missing_worker_rejects_an_unfinished_draft() {
    let _lock = FIXTURE.lock().unwrap();
    configure(256 | 512, 3);
    let original = b"Can you pick me up?";
    let mut bytes = *original;
    let mut reverse = None;
    let mut router = crate::language::Router::default();
    assert!(unsafe { outgoing(bytes.as_ptr(), bytes.len() as u32) });
    QUEUE.lock().unwrap().preview = Some("partial".to_owned());
    tick(
        Page::Utf8,
        1,
        None,
        Path::new("."),
        &mut reverse,
        &mut router,
    );
    // A failed request must leave the native field untouched, even if a
    // preview was already available when the worker disconnected.
    assert_eq!(
        unsafe { outgoing_result(bytes.as_mut_ptr(), bytes.len() as u32) },
        -1
    );
    assert_eq!(&bytes, original);
    assert!(QUEUE.lock().unwrap().outgoing.is_none());
    cancel_draft();
    assert_eq!(
        unsafe { outgoing_result(bytes.as_mut_ptr(), bytes.len() as u32) },
        0
    );
    assert!(unsafe { outgoing(bytes.as_ptr(), bytes.len() as u32) });
    assert_eq!(
        unsafe { outgoing_result(bytes.as_mut_ptr(), bytes.len() as u32) },
        0
    );
    configure(0, 0);
}

#[test]
fn single_path_changes_preserve_sibling_work_and_drafts() {
    let _lock = FIXTURE.lock().unwrap();
    configure(15 | 512, 3);
    assert!(unsafe { outgoing_route(b"Reply".as_ptr(), 5, true) });
    let outgoing = outgoing_epoch();
    let display = display_epoch();
    let cef = cef_epoch();
    {
        let mut q = QUEUE.lock().unwrap();
        q.observe(Surface::Dialog, b"First", Instant::now());
        q.observe(Surface::Bubble, b"Second", Instant::now());
    }
    invalidate_routes(crate::online::Changes(2 | 64));
    let q = QUEUE.lock().unwrap();
    assert_eq!(q.pending.len(), 1);
    assert_eq!(q.pending[0].kind, Surface::Bubble);
    assert_eq!(q.outgoing.as_deref(), Some("Reply"));
    assert_eq!(outgoing_epoch(), outgoing);
    assert_eq!(display_epoch(), display);
    assert_eq!(cef_epoch(), cef);
    drop(q);
    configure(0, 0);
}

#[test]
fn route_change_preserves_the_other_direction() {
    use crate::online::Changes;
    let _lock = FIXTURE.lock().unwrap();
    configure(2 | 512, 3);
    let incoming = translation_epoch();
    let outgoing = outgoing_epoch();
    assert!(unsafe { outgoing_route(b"Reply".as_ptr(), 5, true) });
    let revision = draft_revision();
    {
        let mut q = QUEUE.lock().unwrap();
        q.observe(Surface::Dialog, b"First", Instant::now());
        q.preview = Some("partial".into());
    }
    invalidate_routes(Changes(63));
    assert_ne!(translation_epoch(), incoming);
    assert_eq!(outgoing_epoch(), outgoing);
    assert_eq!(draft_revision(), revision);
    let incoming = translation_epoch();
    {
        let mut q = QUEUE.lock().unwrap();
        assert!(q.pending.is_empty());
        assert_eq!(q.revision, revision);
        assert_eq!(q.outgoing.as_deref(), Some("Reply"));
        assert_eq!(q.outgoing_path, 128);
        assert_eq!(q.preview.as_deref(), Some("partial"));
        q.reply = Some("final".into());
        q.observe(Surface::Dialog, b"Second", Instant::now());
    }
    invalidate_routes(Changes(192));
    assert_eq!(translation_epoch(), incoming);
    assert_ne!(outgoing_epoch(), outgoing);
    let q = QUEUE.lock().unwrap();
    assert_eq!(q.pending.len(), 1);
    assert!(q.outgoing.is_none() && q.preview.is_none() && q.reply.is_none());
    drop(q);
    configure(0, 0);
}

#[test]
fn outgoing_path_is_bound_to_the_accepted_revision(){
    let _lock=FIXTURE.lock().unwrap();
    configure(768,3);
    unsafe{
        assert!(outgoing_route(b"Hello".as_ptr(),5,false));
        let revision=QUEUE.lock().unwrap().revision;
        assert_eq!(QUEUE.lock().unwrap().outgoing_path,64);
        assert!(!outgoing_route(b"/help".as_ptr(),5,true));
        assert_eq!(QUEUE.lock().unwrap().outgoing_path,64);
        assert_eq!(QUEUE.lock().unwrap().revision,revision);
        assert!(outgoing_route(b"Reply".as_ptr(),5,true));
        assert_eq!(QUEUE.lock().unwrap().outgoing_path,128);
        assert_ne!(QUEUE.lock().unwrap().revision,revision);
    }
    configure(0,3);
}
#[test]
#[ignore = "requires installed offline ru-en model"]
fn room_and_world_resume_on_legacy_server() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mode = crate::view::MODES.iter().position(|m| m.0 == "ru-en").unwrap();
    let features = crate::compat::Features::session(0x172f, false);
    let mut worker = Service::installed(root.clone(), "ru-en").unwrap();
    let mut router = crate::language::Router::default();
    let mut reverse = None;
    let samples = [
        (1, "Подключаемся к игре..."),
        (1, "Не удалось установить соединение. Повторяем подключение"),
        (4, "Где можно арендовать машину?"),
        (8, "Центральный вокзал"),
    ];
    let draw = |(kind, text): (u32, &str)| unsafe {
        let mut out = [0; 1024];
        let n = if kind == 1 {
            chat_presentation(text.as_ptr() as usize, text.as_ptr(), text.len() as u32,
                out.as_mut_ptr(), out.len() as u32, 0xffffff)
        } else {
            world_text_utf8(kind, text.as_ptr(), text.len() as u32,
                out.as_mut_ptr(), out.len() as u32, 0xffffff)
        };
        std::str::from_utf8(&out[..n as usize]).unwrap().to_owned()
    };
    configure(features.select(mode, 4947).enabled, 0);
    assert!(samples.iter().all(|&sample| draw(sample).is_empty()));
    assert!(QUEUE.lock().unwrap().pending.is_empty());
    configure(features.select(mode, 4943).enabled, 0);
    let started = Instant::now();
    loop {
        assert!(worker.poll() && started.elapsed() < Duration::from_secs(30));
        let translated = samples.map(draw);
        if translated.iter().all(|s| !s.is_empty()) {
            for ((_, raw), result) in samples.iter().zip(&translated) {
                assert_ne!(*raw, result.as_str());
                assert!(result.chars().any(|c| c.is_ascii_alphabetic()));
            }
            println!("RU to EN after resume: {translated:?}");
            break;
        }
        tick(Page::Cp1251, mode, Some(&mut worker), &root, &mut reverse, &mut router);
        router.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    update_flags(1);
    assert!(samples[2..].iter().all(|&sample| draw(sample).is_empty()));
    assert!(!draw(samples[0]).is_empty());
    configure(0, 0);
}

#[test]
fn world_font_keeps_bubbles_and_labels_independent() {
    let _lock = FIXTURE.lock().unwrap();
    let raw = "У вокзала".as_bytes();
    let mut out = [0; 128];
    let mut draw = |kind| unsafe {
        let n = world_text_utf8(kind, raw.as_ptr(), raw.len() as u32, out.as_mut_ptr(), 128, 0xffffff);
        out[..n as usize].to_vec()
    };
    for (enabled, kind) in [(4, Surface::Utf8Bubble), (8, Surface::Utf8Label)] {
        configure(enabled, 0);
        assert!(draw(0).is_empty());
        assert!(draw(12 ^ enabled).is_empty());
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        assert!(draw(enabled).is_empty());
        {
            let mut queue = QUEUE.lock().unwrap();
            assert_eq!(queue.pending[0].kind, kind);
            queue.complete(kind, raw.to_vec(), Ready::Text("At the station".into()));
        }
        assert_eq!(draw(enabled), b"At the station");
        update_flags(0);
        assert!(draw(enabled).is_empty());
        assert!(QUEUE.lock().unwrap().pending.is_empty());
    }
    configure(0, 0);
}

#[test]
fn opt_in_and_input_validation() {
    let _lock = FIXTURE.lock().unwrap();
    configure(4, 0);
    let v = b"taxi";
    let mut out = [0u8; 32];
    unsafe {
        assert_eq!(
            surface_text(0, 8, v.as_ptr(), 4, out.as_mut_ptr(), 32, 0),
            0
        );
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        for _ in 0..10 {
            surface_text(0, 4, v.as_ptr(), 4, out.as_mut_ptr(), 32, 0);
        }
        assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
        surface_text(1, 4, b"other".as_ptr(), 5, out.as_mut_ptr(), 32, 0);
        assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
        assert!(outgoing(b"Taxi".as_ptr(), 4));
        let old = QUEUE.lock().unwrap().revision;
        assert!(outgoing(b"Taxi".as_ptr(), 4));
        assert_ne!(old, QUEUE.lock().unwrap().revision);
        QUEUE.lock().unwrap().reply = Some("stale".into());
        let guard = QUEUE.lock().unwrap();
        cancel_draft();
        drop(guard);
        assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 0);
        let epoch = translation_epoch();
        invalidate_translations();
        assert_ne!(epoch, translation_epoch());
        assert!(QUEUE.lock().unwrap().outgoing.is_none());
        QUEUE.lock().unwrap().reply = Some("old".into());
        assert!(outgoing(b"Taxi now".as_ptr(), 8));
        assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 0);
        QUEUE.lock().unwrap().preview = Some("draft".into());
        assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 2);
        assert!(outgoing(b"New".as_ptr(), 3));
        assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 0);
        for cmd in [
            " /pay",
            "/me открывает дверь",
            "/do Закрыто",
            "/sms 152 Привет",
            "/sms Привет 152",
            "/login test",
        ] {
            assert!(!outgoing(cmd.as_ptr(), cmd.len() as u32));
        }
        assert!(!outgoing(b"a\nb".as_ptr(), 3));
    }
}

#[test]
fn serbian_room_output_survives_legacy_input_and_decoder_change_cancels_drafts() {
    let _lock = FIXTURE.lock().unwrap();
    let body = "Где вокзал?".as_bytes();
    let mut buf = [0; 128];
    let flags = 1 | 256 | 512;
    configure(flags, Page::Cp1251 as u32);
    let old = outgoing_epoch();
    assert_eq!(host(body, &mut buf, 0), 0);
    let value = "Čekam kod škole. Šta radiš?";
    assert!(Page::Cp1251.encode_chat(value, 128).is_err());
    let work = QUEUE.lock().unwrap().front_work().unwrap();
    assert!(QUEUE.lock().unwrap().deliver(work.clone(), Ready::Text(value.into())));
    let size = host(body, &mut buf, 0);
    assert_eq!(&buf[..size], value.as_bytes());
    assert!(unsafe { outgoing(b"Hello".as_ptr(), 5) });
    QUEUE.lock().unwrap().reply = Some("Привет".into());
    assert_eq!(unsafe { outgoing_result(buf.as_mut_ptr(), 128) }, 1);
    configure(flags, Page::Cp950 as u32);
    assert_ne!(old, outgoing_epoch());
    assert_eq!(unsafe { outgoing_result(buf.as_mut_ptr(), 128) }, 0);
    assert!(!QUEUE.lock().unwrap().deliver(work, Ready::Text("obsolete".into())));
    assert_eq!(host(body, &mut buf, 0), 0);
    configure(0, 0);
}
