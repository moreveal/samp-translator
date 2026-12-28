use super::*;

#[test]
fn document_collects_all_missing_cells_and_keeps_colored_markers() {
    struct Online(Vec<String>, bool);
    impl Engine for Online {
        fn preserve_styles(&self) -> bool { true }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            self.0.push(text.to_string());
            if !self.1 { return Answer::Pending; }
            match text {
                "Comandos" => Answer::Final("Commands"),
                "Comandos importantes" => Answer::Final("Important commands"),
                "Sair" => Answer::Final("Exit"),
                _ => panic!("Unexpected field: {text}"),
            }
        }
    }
    let raw = "{FFFF00}2. {FFFFFF}Comandos\t{555555}— {BBBBBB}Comandos importantes\nSair";
    let doc = Document::new(raw.as_bytes(), Page::Utf8, &[]).unwrap();
    let mut engine = Online(vec![], false);
    assert!(matches!(render(&doc, &mut engine, 2, false), Output::Pending));
    assert_eq!(engine.0, ["Comandos", "Comandos importantes", "Sair"]);
    engine.1 = true;
    assert_eq!(render(&doc, &mut engine, 2, false).tagged(0).unwrap(),
        "{FFFF00}2. {FFFFFF}Commands\t{555555}— {BBBBBB}Important commands\nExit");
}

#[test]
fn document_distance_keeps_value_out_of_reusable_fields() {
    struct Local;
    impl Engine for Local {
        fn languages(&self) -> (&str, &str) { ("pt", "en") }
        fn alignment(&self) -> Alignment { Alignment::ColorsAndIntegers }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            match text {
                "Entrega" => Answer::Final("Delivery"),
                "Distancia:" => Answer::Final("Distance:"),
                "metros" => Answer::Final("meters"),
                _ => panic!("Unexpected query {text:?}"),
            }
        }
    }
    for surface in [1,2,4,8,16,32,256] {
        for n in ["898","879","569","-2.5","3,75","001","15%","00:27","$5,000","1–20"] {
            let raw = format!("Entrega\nDistancia: {n} metros");
            let doc = Document::new(raw.as_bytes(), Page::Utf8, &[]).unwrap();
            assert_eq!(render(&doc, &mut Local, surface, false).tagged(0).unwrap(),
                format!("Delivery\nDistance: {n} meters"));
        }
    }
}
#[test]
fn refused_alignment_falls_back_and_stops_probing() {
    #[derive(Default)]
    struct Refusal(Observer, usize);
    impl Engine for Refusal {
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            if text.starts_with(crate::alignment::ALIGNED) {
                self.1 += 1;
                return Answer::Failed;
            }
            assert!(text.starts_with("Вы получили "));
            Answer::Final("You received the item")
        }
        fn boundary(&mut self, source: u16, doc: &Document) -> Option<usize> {
            self.0.observe(source, doc)
        }
        fn observer(&mut self) -> Option<&mut Observer> {
            Some(&mut self.0)
        }
        fn alignment(&self) -> Alignment {
            Alignment::ColorsAndIntegers
        }
    }
    let mut engine = Refusal::default();
    for value in ["ключ", "пакет", "часы", "письмо", "карту"] {
        let raw = format!("Вы получили {value}");
        let doc = Document::new(raw.as_bytes(), samp_text::Page::Utf8, &[]).unwrap();
        assert_eq!(
            render(&doc, &mut engine, 1, false).tagged(0).as_deref(),
            Some("You received the item")
        );
    }
    assert_eq!(engine.1, 1);
}
use samp_text::Page;
#[test]
fn scoped_reply_keeps_one_body_for_two_independent_conversations() {
    use samp_text::conversation::{History, Identity, Scope};
    use std::{collections::HashMap, time::Instant};

    #[derive(Default)]
    struct ContextFixture(HashMap<(Scope, String), String>);
    impl Engine for ContextFixture {
        fn query(&mut self, _: &str, _: bool) -> Answer<'_> {
            Answer::Final("Обычный перевод")
        }
        fn query_turn(&mut self, turn: &Turn<'_>) -> Answer<'_> {
            let key = (turn.scope.unwrap(), turn.current.to_owned());
            let result = self
                .0
                .entry(key)
                .or_insert_with(|| match turn.previous.as_slice() {
                    ["The window is here."] => "Я его вижу.".into(),
                    ["The car is here."] => "Я её вижу.".into(),
                    _ => panic!("Cross-channel evidence"),
                });
            Answer::Final(result)
        }
    }
    let mut history = History::default();
    let mut engine = ContextFixture::default();
    let now = Instant::now();
    let a = Identity {
        speaker: 20,
        channel: 3,
        generation: 1,
    };
    let b = Identity {
        speaker: 21,
        channel: 4,
        generation: 1,
    };
    let body = "I can see it.";
    let doc = Document::new(body.as_bytes(), Page::Utf8, &[]).unwrap();
    history.begin(now, Some(a), "The car is here.", true);
    history.begin(now, Some(b), "The window is here.", true);
    for (person, expected) in [(b, "Я его вижу."), (a, "Я её вижу.")] {
        let turn = history.begin(now, Some(person), body, true);
        for _ in 0..2 {
            assert_eq!(
                incoming(&doc, &mut engine, &turn).tagged(0).as_deref(),
                Some(expected)
            );
        }
    }
    assert_eq!(engine.0.len(), 2);
    let unknown = history.begin(now, None, body, true);
    assert_eq!(
        incoming(&doc, &mut engine, &unknown).tagged(0).as_deref(),
        Some("Обычный перевод.")
    );
    assert_eq!(doc.raw(), body.as_bytes());
}
struct Echo(bool);
impl Engine for Echo {
    fn query(&mut self, text: &str, live: bool) -> Answer<'_> {
        assert_eq!(text, "가");
        if live && !self.0 {
            Answer::Preview("a".into())
        } else {
            Answer::Final("A")
        }
    }
}
#[test]
fn compact_commands_keep_exact_boundaries() {
    struct Prose;
    impl Engine for Prose {
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "cmd");
            Answer::Final("word")
        }
    }
    let source = "cmd (/cmd)tail /cmd(arg) /(arg)cmd /cmd /cmd cmd";
    let doc = Document::new(source.as_bytes(), Page::Utf8, &[]).unwrap();
    let commands: Vec<_> = doc
        .spans()
        .filter(|s| s.0 == Kind::Command)
        .map(|s| s.1)
        .collect();
    assert_eq!(
        commands,
        ["(/cmd)tail", "/cmd(arg)", "/(arg)cmd", "/cmd", "/cmd"]
    );
    for live in [false, true] {
        assert_eq!(
            render(&doc, &mut Prose, 1, live).tagged(0xffffff).unwrap(),
            "word (/cmd)tail /cmd(arg) /(arg)cmd /cmd /cmd word"
        );
    }
}

#[test]
fn protected_commands_do_not_reach_the_engine() {
    for value in ["/sms 11 hello", "  /me waves", "{FF0000} /do secret"] {
        let doc = Document::new(value.as_bytes(), Page::Utf8, &[]).unwrap();
        for live in [true, false] {
            assert!(matches!(
                render(&doc, &mut Echo(true), 1, live),
                Output::Failed
            ));
        }
    }
}
#[test]
fn two_highlights_move_across_a_verified_integer() {
    struct Linked;
    impl Engine for Linked {
        fn alignment(&self) -> Alignment {
            Alignment::ColorsAndIntegers
        }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "\x1eСиние\x1f машины купили \x1f2\x1f \x1fбрата\x1f.");
            Answer::Final("2:2\x1f4: brothers\x1f1: bought\x1f0: blue\x1f1: cars\x1f5:.")
        }
    }
    let line = "{0000FF}Синие{FFFFFF} машины купили 2 {00FF00}брата{FFFFFF}.";
    let doc = Document::new(line.as_bytes(), Page::Utf8, &[]).unwrap();
    let out = render(&doc, &mut Linked, 2, false);
    assert_eq!(
        out.tagged(0x123456).unwrap(),
        "{FFFFFF}2{00FF00} brothers{FFFFFF} bought{0000FF} blue{FFFFFF} cars."
    );
}

#[test]
fn failed_numeric_link_keeps_reordered_styles_on_both_sides() {
    struct NumericFailure(Vec<String>);
    impl Engine for NumericFailure {
        fn alignment(&self) -> Alignment {
            Alignment::ColorsAndIntegers
        }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            self.0.push(text.to_owned());
            match text {
                "\x1eКлюч \x1fнашёл \x1f2\x1f двери \x1fоткрыл" => {
                    Answer::Failed
                }
                "\x1eКлюч \x1fнашёл" => Answer::Final("1:Found\x1f0: the key"),
                "\x1eдвери \x1fоткрыл" => Answer::Final("1:opened\x1f0: doors"),
                _ => panic!("Unexpected fragment"),
            }
        }
    }
    let line = "Ключ {FF0000}нашёл {FFFFFF}2{00FF00} двери {FFFFFF}открыл";
    let doc = Document::new(line.as_bytes(), Page::Utf8, &[]).unwrap();
    let mut engine = NumericFailure(Vec::new());
    let out = render(&doc, &mut engine, 1, false);
    assert_eq!(engine.0.len(), 3);
    assert_eq!(
        out.tagged(0x123456).unwrap(),
        "{FF0000}Found{123456} the key{FF0000} {FFFFFF}2{00FF00} {FFFFFF}opened{00FF00} doors"
    );
    assert_eq!(doc.raw(), line.as_bytes());
}

#[test]
fn alignment_restores_each_subscribers_base() {
    struct Reordered;
    impl Engine for Reordered {
        fn alignment(&self) -> Alignment {
            Alignment::ColorsAndIntegers
        }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "\x1eone \x1ftwo");
            Answer::Final("1:second\x1f1: word\x1f0: first")
        }
    }
    let doc = Document::new(b"one {FF0000}two", Page::Utf8, &[]).unwrap();
    let out = render(&doc, &mut Reordered, 2, false);
    assert_eq!(
        out.tagged(0x80112233).unwrap(),
        "{FF0000}second word{112233} first"
    );
    assert_eq!(
        out.tagged(0xffffff).unwrap(),
        "{FF0000}second word{FFFFFF} first"
    );
}
#[test]
fn color_only_preserves_current_numbers_and_never_styles_a_draft() {
    struct Colors;
    impl Engine for Colors {
        fn alignment(&self) -> Alignment {
            Alignment::Colors
        }
        fn query(&mut self, text: &str, live: bool) -> Answer<'_> {
            assert!(!live);
            match text {
                "\x1eЧасы в Игре: \x1fСегодня:" => {
                    Answer::Final("0:Hours in Game: \x1f1:Today:")
                }
                "часов" => Answer::Final("hours"),
                _ => panic!("Unexpected color or number in request"),
            }
        }
    }
    for n in [0, 3, 17] {
        let raw = format!("{{0099FF}}Часы в Игре: {{FFCC00}}Сегодня: {n} часов");
        let doc = Document::new(raw.as_bytes(), Page::Utf8, &[]).unwrap();
        assert_eq!(
            render(&doc, &mut Colors, 1, false)
                .tagged(0x123456)
                .unwrap(),
            format!("{{0099FF}}Hours in Game: {{FFCC00}}Today: {n} hours")
        );
        assert!(matches!(render(&doc, &mut Colors, 0, true), Output::Failed));
    }
    let frame = "{0099FF}└────{FFCC00}────┘";
    let doc = Document::new(frame.as_bytes(), Page::Utf8, &[]).unwrap();
    assert_eq!(
        render(&doc, &mut Colors, 1, false)
            .tagged(0x123456)
            .as_deref(),
        Some(frame)
    );
}
#[test]
fn whole_phrase_without_links() {
    struct Plain(usize);
    impl Engine for Plain {
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            self.0 += 1;
            assert_eq!(text, "Open the door.");
            Answer::Final("Открой дверь.")
        }
    }
    let mut engine = Plain(0);
    for id in [1, 2, 4, 8, 16, 32, 64] {
        for (input, expected) in [
            ("Open {FF0000}{00FF00}the door{112233}.", "Открой дверь."),
            ("{00FF00}Open {00FF00}the door.", "{00FF00}Открой дверь."),
        ] {
            let doc = Document::new(input.as_bytes(), Page::Utf8, &[]).unwrap();
            assert_eq!(
                render(&doc, &mut engine, id, false)
                    .tagged(0x123456)
                    .unwrap(),
                expected
            );
        }
    }
    assert_eq!(engine.0, 14);
}
#[test]
fn provider_uses_final_pair_without_decoder_attention() {
    use crate::alignment::{AlignmentEngine, Link};
    struct Translator(bool);
    impl Engine for Translator {
        fn alignment(&self) -> Alignment {
            if self.0 {
                Alignment::ColorsAndIntegers
            } else {
                Alignment::None
            }
        }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert_eq!(text, "Выключи его.");
            Answer::Final("Turn it off.")
        }
    }
    struct Fixture(std::cell::Cell<usize>);
    impl AlignmentEngine for Fixture {
        fn links(&self, source: &[&str], target: &str) -> Option<Vec<Link>> {
            self.0.set(self.0.get() + 1);
            assert_eq!(source, ["Выключи", " его."]);
            assert_eq!(target, "Turn it off.");
            Some(
                [(0..4, 1), (4..7, 2), (7..11, 1), (11..12, 0)]
                    .into_iter()
                    .map(|(target, sources)| Link { target, sources })
                    .collect(),
            )
        }
    }
    let fixture = Fixture(std::cell::Cell::new(0));
    for decoder in [true, false] {
        for id in [1, 2, 4, 8] {
            for (line, expected) in [
                (
                    "{AA0000}Выключи{00AA00} его.",
                    "{AA0000}Turn{00AA00} it{AA0000} off{123456}.",
                ),
                ("{00AA00}Выключи{00AA00} его.", "{00AA00}Turn it off."),
            ] {
                let doc = Document::new(line.as_bytes(), Page::Utf8, &[]).unwrap();
                let out =
                    render_with(&doc, &mut Translator(decoder), id, false, Some(&fixture));
                assert_eq!(out.tagged(0x123456).unwrap(), expected);
            }
        }
    }
    assert_eq!(fixture.0.get(), 8);
}
#[test]
fn custom_source_and_engine() {
    let raw = b"\x81\t123";
    let doc = Document::decode_with(raw, Page::Cp1251, &[], |_, bytes| {
        Ok(bytes
            .iter()
            .map(|b| if *b == 0x81 { '가' } else { *b as char })
            .collect())
    })
    .unwrap();
    assert_eq!(doc.raw(), raw);
    assert_ne!(doc.text(), Page::Cp1251.decode(raw).unwrap());
    let mut engine = Echo(false);
    assert!(render(&doc, &mut engine, 64, true).tagged(0).is_none());
    engine.0 = true;
    for id in [1, 2, 4, 8, 64] {
        assert_eq!(
            render(&doc, &mut engine, id, false).tagged(0).unwrap(),
            "A\t123"
        );
    }
    assert_eq!(
        render(&doc, &mut engine, 64, true).tagged(0).unwrap(),
        "A\t123"
    );
}


#[test]
fn shared_case_formats_final_answers_without_editing_typed_spans() {
    struct Fixed(&'static str, Alignment);
    impl Engine for Fixed {
        fn alignment(&self) -> Alignment {
            self.1
        }
        fn query(&mut self, _: &str, _: bool) -> Answer<'_> {
            Answer::Final(self.0)
        }
    }

    for (source, response, expected) in [
        ("иди домой", "Go home now, Alice.", "go home now, Alice"),
        ("СТОЙ ЗДЕСЬ!", "Stay here!", "STAY HERE!"),
        ("odjedź stąd", "Їдь далі", "їдь далі"),
        ("иди Домой", "Go home", "Go home"),
        ("я согласен", "I agree", "I agree"),
        ("введи команду /pay", "Enter the command", "Enter the command /pay"),
        ("отправь 500", "Send the amount", "Send the amount 500"),
        ("заплати сейчас", "Pay /cash now", "Pay /cash now"),
    ] {
        let doc = Document::new(source.as_bytes(), Page::Utf8, &[]).unwrap();
        for path in [1, 2, 64, 128] {
            let out = render(&doc, &mut Fixed(response, Alignment::None), path, path >= 64);
            assert_eq!(out.tagged(0xffffff).as_deref(), Some(expected), "{source}");
        }
        assert_eq!(doc.raw(), source.as_bytes());
    }

    let doc = Document::new("иди {FF0000}домой".as_bytes(), Page::Utf8, &[]).unwrap();
    let mut engine = Fixed("0:Go \x1f1:home", Alignment::Colors);
    assert_eq!(
        render(&doc, &mut engine, 1, false).tagged(0xffffff).as_deref(),
        Some("go {FF0000}home")
    );
}


#[test]
fn shared_ending_keeps_authored_punctuation_and_color_boundaries() {
    struct Fixed(&'static str, Alignment);
    impl Engine for Fixed {
        fn alignment(&self) -> Alignment {
            self.1
        }
        fn query(&mut self, _: &str, _: bool) -> Answer<'_> {
            Answer::Final(self.0)
        }
    }

    for (source, response, expected) in [
        ("ты где??", "Where are you?", "where are you??"),
        ("Где ты?!", "Where are you.", "Where are you?!"),
        ("Где ты", "Where are you.", "Where are you"),
        ("Беги!", "Run", "Run!"),
        ("Er wartet…", "He is waiting.", "He is waiting…"),
        ("你在哪？？", "Where are you?", "Where are you？？"),
        ("Позвони завтра", "Call Dr.", "Call Dr."),
        ("Смотри ссылку", "See example.com.", "See example.com."),
        ("Скажи это?", "Say \"this\".", "Say \"this\"."),
        ("Введи команду /pay", "Enter the command.", "Enter the command. /pay"),
        ("Заплати 500", "Pay.", "Pay. 500"),
        ("ты где??  ", "Where are you?", "Where are you??  "),
    ] {
        let doc = Document::new(source.as_bytes(), Page::Utf8, &[]).unwrap();
        for path in [1, 2, 64, 128] {
            let out = render(&doc, &mut Fixed(response, Alignment::None), path, path >= 64);
            assert_eq!(out.tagged(0xffffff).as_deref(), Some(expected), "{source}");
        }
        assert_eq!(doc.raw(), source.as_bytes());
    }

    for response in [
        "0:Are you \x1f1:here",
        "0:Are you \x1f1:here.\x1f0:!",
    ] {
        let doc = Document::new("ты {FF0000}тут??".as_bytes(), Page::Utf8, &[]).unwrap();
        let mut engine = Fixed(response, Alignment::Colors);
        assert_eq!(
            render(&doc, &mut engine, 1, false).tagged(0xffffff).as_deref(),
            Some("are you {FF0000}here??")
        );
    }
}
