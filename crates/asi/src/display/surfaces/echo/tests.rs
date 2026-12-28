use super::*;
use crate::pipeline::{Alignment, Answer, Engine};
use crate::surfaces::tests::FIXTURE;

fn document(s: &str) -> Document {
    Document::new(s.as_bytes(), Page::Utf8, &[]).unwrap()
}

#[test]
fn echo_restores_authored_question_after_command_dispatch() {
    unsafe extern "C" {
        fn st_check_command_echo(source: *const u8, translated: *const u8) -> bool;
    }
    struct Wrapper;
    impl Engine for Wrapper {
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "Question", "the sent body must never reach the model");
            Answer::Final("Вопрос")
        }
    }
    let _lock = FIXTURE.lock().unwrap();
    configure(5, 0);
    let source = "что за глупый сигнал каждый раз пока я еду в машине?";
    let sent = "what's the stupid signal every time I go in the car?";
    for prefix in ["/ask ", "  /MiXeD   152 "] {
        let input = std::ffi::CString::new(format!("{prefix}{source}")).unwrap();
        let wire = std::ffi::CString::new(format!("{prefix}{sent}")).unwrap();
        assert!(unsafe { st_check_command_echo(input.as_ptr().cast(), wire.as_ptr().cast()) });
        let line = format!("{{AA00FF}}[Question] {{FFFFFF}}{sent}");
        let raw = Page::Cp1251.encode_display(&line, 144).unwrap();
        let doc = Document::new(&raw, Page::Cp1251, &[]).unwrap();
        let view = incoming_view(&doc).expect("missing command body");
        assert_eq!(view.raw(), raw);
        assert_eq!(
            render(&view, &mut Wrapper, 1, false).tagged(0).unwrap(),
            format!("{{AA00FF}}[Вопрос] {{FFFFFF}}{source}"),
        );
        assert_eq!(incoming_utf8(sent).unwrap().text(), source);
        configure(5, 0);
    }
    configure(0, 0);
}

#[test]
fn echo_only_translates_surrounding_text() {
    struct Translate(Alignment);
    impl Engine for Translate {
        fn alignment(&self) -> Alignment {
            self.0
        }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            Answer::Final(match text {
                "Dante говорит:" => "Dante says:",
                "тихо" => "quietly",
                _ => panic!("unexpected model input"),
            })
        }
    }
    let mut receipts = Receipts::default();
    let now = Instant::now();
    for (sent, display) in [
        ("I need a car", "I need a car"),
        ("Мне нужна машина", "I need a car"),
        (
            "Мне нужны {ff0000}2 машины [Y]",
            "I need {ff0000}2 cars [Y]",
        ),
    ] {
        let line = format!("Dante говорит: {sent} {{ABCDEF}}тихо");
        let doc = document(&line);
        receipts.record(sent, display, now);
        let view = receipts.protect(&doc, now).unwrap();
        assert_eq!(doc.text(), line);
        assert_eq!(view.raw(), doc.raw());
        assert_eq!(receipts.protect(&doc, now).unwrap().text(), view.text());
        for mode in [
            Alignment::None,
            Alignment::Colors,
            Alignment::ColorsAndIntegers,
        ] {
            let result = render(&view, &mut Translate(mode), 1, false);
            assert_eq!(
                result.tagged(0).unwrap(),
                format!("Dante says: {display} {{ABCDEF}}quietly")
            );
        }
    }
}

#[test]
fn echo_is_bounded_exact_and_reusable_for_four_seconds() {
    let mut receipts = Receipts::default();
    let now = Instant::now();
    for s in ["", " /help", "bad\nline"] {
        receipts.record(s, s, now);
    }
    assert!(receipts.0.is_empty());
    receipts.record("да", "yes", now);
    receipts.record("да", "sure", now);
    receipts.record("да ладно", "come on", now);
    assert!(receipts.protect(&document("Да"), now).is_none());
    assert_eq!(
        receipts.protect(&document("да ладно"), now).unwrap().text(),
        "come on"
    );
    for ms in [0, 100, 3999] {
        assert_eq!(
            receipts
                .protect(&document("да"), now + Duration::from_millis(ms))
                .unwrap()
                .text(),
            "sure"
        );
    }
    assert!(
        receipts
            .protect(&document("да"), now + Duration::from_secs(4))
            .is_none()
    );
    // Use distinct text spans. Changing a number alone leaves the same
    // text eligible for protection in every remaining receipt.
    for i in 0..=MAX_SENDS {
        receipts.record(&format!("message {}", "x".repeat(i + 1)), "original", now);
    }
    assert_eq!(receipts.0.len(), MAX_SENDS);
    assert!(receipts.protect(&document("message x"), now).is_none());
}

#[test]
fn echo_text_spans_survive_separate_draws_reordering_and_repetition() {
    let now = Instant::now();
    let mut receipts = Receipts::default();
    receipts.record("152 come here | hurry", "152 иди сюда | быстрее", now);
    receipts.record("later", "позже", now);
    for (line, expected) in [
        ("hurry", "быстрее"),
        ("152 come here | hurry", "152 иди сюда | быстрее"),
        (
            "{00ff00}hurry [7] come here, hurry",
            "{00ff00}быстрее [7] иди сюда, быстрее",
        ),
        ("later: come here", "позже: иди сюда"),
    ] {
        let doc = document(line);
        let view = receipts.protect(&doc, now).unwrap();
        assert_eq!(view.text(), expected);
        assert_eq!(view.spans().map(|(_, s)| s).collect::<String>(), expected);
        assert_eq!(view.raw(), line.as_bytes());
    }
    for unrelated in ["152", "come", "here", "Hurry"] {
        assert!(receipts.protect(&document(unrelated), now).is_none());
    }
    // Do not match substituted text a second time.
    receipts.record("быстрее", "faster", now);
    assert_eq!(
        receipts.protect(&document("hurry"), now).unwrap().text(),
        "быстрее"
    );
    // A changed structure has no independent mapping for a partial echo.
    receipts.record("5 passengers", "пассажиров 5", now);
    let view = receipts.protect(&document("passengers"), now).unwrap();
    assert_eq!(
        view.spans().collect::<Vec<_>>(),
        [(Kind::Echo, "passengers")]
    );
}

#[test]
fn echo_respects_graphemes_and_structured_nodes() {
    let mut receipts = Receipts::default();
    let now = Instant::now();
    for (sent, line) in [
        ("FF", "{FF0000}"),
        ("a", "a\u{301}"),
        ("12", "123"),
        ("go", "/go"),
    ] {
        receipts.record(sent, sent, now);
        assert!(receipts.protect(&document(line), now).is_none());
    }
    receipts.record("{FF0000}текст", "{0000FF}text", now);
    let view = receipts.protect(&document("{FF0000}текст"), now).unwrap();
    assert_eq!(
        view.spans().collect::<Vec<_>>(),
        [(Kind::Color(0xff0000), "{FF0000}"), (Kind::Echo, "текст")]
    );
}

fn send(epoch: u32) {
    let sent = "Мне нужна машина";
    let source = "I need a car";
    unsafe {
        chat_sent(
            epoch,
            sent.as_ptr(),
            sent.len() as u32,
            source.as_ptr(),
            source.len() as u32,
        )
    };
}

#[test]
fn echo_records_only_accepted_chat_packets_and_editor_fallback() {
    unsafe extern "C" {
        fn st_check_echo() -> bool;
    }
    let _lock = FIXTURE.lock().unwrap();
    configure(1, 3);
    assert!(unsafe { st_check_echo() });
    let mut q = QUEUE.lock().unwrap();
    let pairs: Vec<_> = q
        .receipts
        .0
        .iter()
        .flat_map(|s| &s.fragments)
        .map(|(text, original)| (text.as_str(), original.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("sent", "original"),
            ("edited", "edited"),
            ("fallback", "source")
        ]
    );
    q.receipts.0.clear();
}

#[test]
fn echo_follows_one_native_row_across_refresh_and_scroll() {
    let _lock = FIXTURE.lock().unwrap();
    configure(1, 0);
    let mut echoes = ChatRows::default();
    let row = |slot, stamp| Row {
        slot,
        stamp,
        color: 0xffffff,
        prefix_color: 0,
        prefix: vec![],
        body: Page::Cp1251.encode_chat("Мне нужна машина", 128).unwrap(),
    };
    let old = [row(99, 1)];
    assert_eq!(echoes.update(&[], &old, Page::Cp1251), old.len());
    send(outgoing_epoch());
    echoes.update(&old, &old, Page::Cp1251);
    let rows = [row(97, 1), row(98, 2), row(99, 2)];
    assert_eq!(echoes.update(&old, &rows, Page::Cp1251), 1);
    assert!(echoes.get(0).is_none());
    assert_eq!(echoes.get(2).unwrap().text(), "I need a car");
    assert_eq!(echoes.get(1).unwrap().text(), "I need a car");
    let next = [row(97, 2), row(98, 2), row(99, 3)];
    QUEUE.lock().unwrap().receipts.expire(Instant::now() + TTL);
    assert_eq!(echoes.update(&rows, &next, Page::Cp1251), 2);
    assert_eq!(echoes.get(0).unwrap().text(), "I need a car");
    assert_eq!(echoes.get(1).unwrap().text(), "I need a car");
    assert!(echoes.get(2).is_none());
    let epoch = outgoing_epoch();
    send(epoch);
    configure(1, 0);
    send(epoch);
    assert!(QUEUE.lock().unwrap().receipts.0.is_empty());
    update_flags(0);
    send(outgoing_epoch());
    assert!(QUEUE.lock().unwrap().receipts.0.is_empty());
}

#[test]
fn echo_applies_to_every_new_row_without_changing_history() {
    let mut q = Queue {
        flags: 1,
        ..Default::default()
    };
    let text = "Мне нужна машина";
    let bytes = text.as_bytes();
    let draw = |q: &mut Queue, id| q.present_owned(Surface::Chat, id, bytes, 0, Instant::now());
    assert!(draw(&mut q, 1).is_none());
    q.complete(Surface::Chat, bytes, Ready::Text("ordinary".into()));
    q.receipts.record(text, "I need a car", Instant::now());
    assert_eq!(draw(&mut q, 1).unwrap(), "ordinary");
    assert_eq!(draw(&mut q, 2).unwrap(), "I need a car");
    let work = q.front_work().unwrap();
    let doc = work.view.clone().unwrap();
    assert!(doc.spans().all(|(k, _)| k == Kind::Echo));
    assert!(q.deliver(work.clone(), Ready::Text(doc.text().into())));
    assert_eq!(draw(&mut q, 2).unwrap(), "I need a car");
    assert_eq!(draw(&mut q, 3).unwrap(), "I need a car");
    q.receipts.expire(Instant::now() + TTL);
    assert_eq!(draw(&mut q, 4).unwrap(), "ordinary");
    assert_eq!(draw(&mut q, 3).unwrap(), "I need a car");
    q.present_owned(Surface::Chat, 2, b"new", 0, Instant::now());
    assert_eq!(draw(&mut q, 2).unwrap(), "ordinary");
    assert!(!q.deliver(work, Ready::Text("stale".into())));
}

#[test]
fn echo_one_send_protects_every_incoming_draw_until_expiry() {
    let _lock = FIXTURE.lock().unwrap();
    let mut q = Queue {
        flags: 15,
        page: 0,
        ..Default::default()
    };
    let now = Instant::now();
    let sent = "Мне нужна машина";
    let line = format!("{{00FF00}}{sent}");
    let original = "{00FF00}I need a car";
    q.receipts.record(sent, "I need a car", now);
    for kind in [
        Surface::Chat,
        Surface::Bubble,
        Surface::Utf8Bubble,
        Surface::Dialog,
        Surface::Label,
        Surface::Utf8Label,
    ] {
        let bytes = kind
            .encoding(Page::Cp1251)
            .encode_display(&line, 128)
            .unwrap();
        q.complete(kind, bytes.as_slice(), Ready::Text("cached".into()));
        for owner in [1, 2] {
            assert_eq!(
                q.present_owned(kind, owner, &bytes, 0, now).unwrap(),
                original
            );
            let work = q.front_work().unwrap();
            assert_eq!(work.kind, kind);
            assert_eq!(work.view.as_ref().unwrap().text(), original);
            assert!(q.deliver(work, Ready::Text(original.into())));
        }
    }
    let native = Page::Cp1251.encode_chat(&line, 128).unwrap();
    for ms in (500..=4500).step_by(500) {
        let time = now + Duration::from_millis(ms);
        assert_eq!(
            q.present_owned(Surface::Bubble, 1, &native, 0, time)
                .unwrap(),
            original
        );
    }
    let after = now + Duration::from_millis(4500);
    for kind in [
        Surface::Chat,
        Surface::Bubble,
        Surface::Utf8Bubble,
        Surface::Dialog,
        Surface::Label,
        Surface::Utf8Label,
    ] {
        let bytes = kind
            .encoding(Page::Cp1251)
            .encode_display(&line, 128)
            .unwrap();
        assert_eq!(
            q.present_owned(kind, 3, &bytes, 0, after).unwrap(),
            "cached"
        );
    }
    assert_eq!(
        q.present_owned(
            Surface::Bubble,
            1,
            &native,
            0,
            after + Duration::from_secs(1)
        )
        .unwrap(),
        "cached"
    );
}

#[test]
fn echo_bubbles_work_with_chat_off_and_both_encodings() {
    let _lock = FIXTURE.lock().unwrap();
    configure(4, 0);
    send(outgoing_epoch());
    let mut out = [0; 128];
    let sent = "Мне нужна машина";
    let native = Page::Cp1251.encode_chat(sent, 128).unwrap();
    let n = unsafe {
        surface_text(
            0,
            4,
            native.as_ptr(),
            native.len() as u32,
            out.as_mut_ptr(),
            128,
            0,
        )
    };
    assert_eq!(&out[..(n & 0x7fff_ffff) as usize], b"I need a car");
    let n = unsafe {
        world_text_utf8(
            4,
            sent.as_ptr(),
            sent.len() as u32,
            out.as_mut_ptr(),
            128,
            0,
        )
    };
    assert_eq!(&out[..n as usize], b"I need a car");
    assert!(incoming_view(&document(sent)).is_some());
    let mut q = QUEUE.lock().unwrap();
    assert_eq!(q.pending.len(), 2);
    assert!(q.presentation(Surface::Chat, sent.as_bytes(), 0).is_none());
    assert!(q.presentation(Surface::Dialog, &native, 0).is_none());
    drop(q);
    configure(0, 0);
    assert!(incoming_view(&document(sent)).is_none());
}

#[test]
#[ignore = "requires installed offline ru-en CPU model"]
fn echo_cpu_restores_original_without_querying_the_body() {
    let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _lock = FIXTURE.lock().unwrap();
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mode = crate::view::MODES
        .iter()
        .position(|m| m.0 == "ru-en")
        .unwrap();
    let mut worker = Service::installed(root.clone(), "ru-en").unwrap();
    let mut router = crate::language::Router::default();
    let mut reverse = None;
    configure(15, 0);
    let start = Instant::now();
    send(outgoing_epoch());
    for (owner, kind, line, expected_requests) in [
        (1, Surface::Chat, "Мне нужна машина", 0),
        (2, Surface::Chat, "Dante говорит: Мне нужна машина", 1),
        (3, Surface::Utf8Bubble, "Мне нужна машина", 1),
        (4, Surface::Bubble, "Мне нужна машина", 1),
        (5, Surface::Label, "Мне нужна машина", 1),
        (6, Surface::Dialog, "Мне нужна машина", 1),
    ] {
        let bytes = kind
            .encoding(Page::Cp1251)
            .encode_display(line, 128)
            .unwrap();
        let shown = loop {
            assert!(worker.poll() && start.elapsed() < Duration::from_secs(30));
            {
                let mut q = QUEUE.lock().unwrap();
                let value = q.present_owned(kind, owner, &bytes, 0, Instant::now());
                if q.pending.is_empty() {
                    break value.unwrap();
                }
            }
            tick(
                Page::Cp1251,
                mode,
                Some(&mut worker),
                &root,
                &mut reverse,
                &mut router,
            );
            labels_tick(Page::Cp1251, Some(&mut worker));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(shown.ends_with("I need a car"));
        assert!(!shown.contains("говорит"));
        assert_eq!(worker.revision, expected_requests);
    }
    configure(0, 0);
}
