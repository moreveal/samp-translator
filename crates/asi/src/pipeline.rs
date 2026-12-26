//! A service owns one session, direction and model. The engine receives
//! only decoded natural text or a structured alignment request.
use crate::{service::Service, structure::Observer};
use samp_text::{Document, Kind, conversation::Turn};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Alignment {
    #[default]
    None,
    Colors,
    ColorsAndIntegers,
}

pub enum Answer<'a> {
    Pending,
    Preview(String),
    Final(&'a str),
    Failed,
}
pub trait Engine {
    fn surface(&mut self, _source: u8) {}
    fn query(&mut self, text: &str, live: bool) -> Answer<'_>;
    /// Only engines with a validated single-reply context input may opt in.
    /// A contextual cache includes the scope and the current source text.
    fn query_turn(&mut self, turn: &Turn<'_>) -> Answer<'_> {
        self.query(turn.current, false)
    }
    fn boundary(&mut self, _source: u8, _doc: &Document) -> Option<usize> {
        None
    }
    fn observer(&mut self) -> Option<&mut Observer> {
        None
    }
    fn preserve_styles(&self) -> bool {
        false
    }
    fn alignment(&self) -> Alignment {
        Alignment::None
    }
}
impl Engine for Service {
    fn surface(&mut self, source: u8) {
        crate::online::prepare_path(self, source);
    }

    fn preserve_styles(&self) -> bool {
        self.paths.contains_key(&self.selected) || self.remote.is_some()
    }
    fn query(&mut self, key: &str, live: bool) -> Answer<'_> {
        if self.path_errors.contains_key(&self.selected) && !self.local_fallback {
            return Answer::Failed;
        }
        let use_path = self
            .paths
            .get(&self.selected)
            .is_some_and(|s| !self.local_fallback || !s.failed.contains(key));
        if use_path && self.paths[&self.selected].ready == false {
            return Answer::Pending;
        }
        if use_path {
            return self.paths.get_mut(&self.selected).unwrap().query(key, live);
        }
        if self.local_unavailable {
            return Answer::Failed;
        }
        if self.failed.contains(key) {
            return Answer::Failed;
        }
        if live {
            if let Some(value) = self.draft(key) {
                return Answer::Preview(value);
            }
        } else {
            self.request(key);
        }
        self.cache
            .get(key)
            .map_or(Answer::Pending, |v| Answer::Final(v))
    }
    fn boundary(&mut self, source: u8, doc: &Document) -> Option<usize> {
        self.plan_boundary(source, doc)
    }
    fn observer(&mut self) -> Option<&mut Observer> {
        Some(&mut self.structure)
    }
    fn alignment(&self) -> Alignment {
        if self.paths.contains_key(&self.selected) || self.remote.is_some() {
            return Alignment::None;
        }
        if self.shared {
            Alignment::Colors
        } else {
            Alignment::ColorsAndIntegers
        }
    }
}

pub struct Part {
    pub kind: Kind,
    pub color: Option<u32>,
    pub text: String,
}
pub enum Output {
    Pending,
    Preview(String),
    Failed,
    Final(Vec<Part>),
}
impl Output {
    pub fn needs_base(&self) -> bool {
        matches!(self, Self::Final(parts) if parts.windows(2).any(|p|p[0].color.is_some() && p[1].color.is_none()))
    }
    pub fn tagged(&self, base: u32) -> Option<String> {
        use std::fmt::Write;
        let Self::Final(parts) = self else {
            return None;
        };
        let mut out = String::new();
        let mut current = None;
        for part in parts {
            if current != part.color && !matches!(part.kind, Kind::Color(_)) {
                write!(out, "{{{:06X}}}", part.color.unwrap_or(base) & 0xffffff).ok()?;
            }
            current = part.color;
            out.push_str(&part.text);
        }
        Some(out)
    }
}
// Typing must bypass both remote route selection and any previously selected worker.
pub fn local_draft(doc: &Document, service: &mut Service, source: u8) -> Output {
    if service.remote.is_some() || service.local_unavailable {
        return Output::Failed;
    }
    service.selected = 0;
    render_with(doc, service, source, true, None)
}

pub fn render(doc: &Document, engine: &mut impl Engine, source: u8, live: bool) -> Output {
    engine.surface(if live && source == 0 { 64 } else { source });
    render_with(doc, engine, source, live, None)
}

/// One complete unstyled utterance can carry separate conditioning data.
/// Structured fields and outgoing text keep the protected document path.
pub fn incoming(doc: &Document, engine: &mut impl Engine, turn: &Turn<'_>) -> Output {
    if turn.scope.is_none() {
        return render(doc, engine, 1, false);
    }
    let mut spans = doc.spans();
    if let Some((Kind::Text, body)) = spans.next()
        && spans.next().is_none()
        && body == turn.current
        && body.trim() == body
        && !body.starts_with('/')
        && body.chars().any(char::is_alphabetic)
    {
        return match engine.query_turn(turn) {
            Answer::Final(text) => Output::Final(vec![Part {
                kind: Kind::Text,
                color: None,
                text: text.to_owned(),
            }]),
            Answer::Failed => Output::Failed,
            _ => Output::Pending,
        };
    }
    render(doc, engine, 1, false)
}

// An independent provider consumes only the final pair. Supplying one
// bypasses decoder attention for styled phrases on every device.
fn render_with(
    doc: &Document,
    engine: &mut impl Engine,
    source: u8,
    live: bool,
    provider: Option<&dyn crate::alignment::AlignmentEngine>,
) -> Output {
    if doc
        .spans()
        .find(|(kind, text)| !matches!(kind, Kind::Color(_)) && !text.trim().is_empty())
        .is_some_and(|(_, text)| text.trim_start().starts_with('/'))
    {
        return Output::Failed;
    }
    let split = if live || provider.is_some() {
        None
    } else {
        engine.boundary(source, doc)
    };
    let spans: Vec<_> = doc.spans().collect();
    // An editable draft has no renderer base color. Use aligned requests for
    // plain contextual numbers only, never synthesize formatting on send.
    let mode = engine.alignment();
    let align = mode != Alignment::None
        && (!live || !spans.iter().any(|(k, _)| matches!(k, Kind::Color(_))));
    let integers = (align && mode == Alignment::ColorsAndIntegers) || (!live && provider.is_some());
    // Rendering restarts at the first cell after each miss. If even the
    // independent plain cells cannot coexist, polling would evict the start
    // of the document forever. Repeated cells only need one cache entry.
    if spans.len() > 2 * crate::service::ANSWER_COUNT {
        let mut keys = std::collections::HashSet::new();
        for cell in spans.split(|(kind, _)| {
            !matches!(kind, Kind::Text | Kind::Color(_)) && !(integers && *kind == Kind::Number)
        }) {
            if let [(Kind::Text, text)] = cell
                && text.chars().any(char::is_alphabetic)
                && keys.insert(text.trim())
                && keys.len() > crate::service::ANSWER_COUNT
            {
                return Output::Failed;
            }
        }
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut color = None;
    let mut pos = 0;
    let mut end = 0;
    let mut protected_until = 0;
    while pos < spans.len() {
        // A cell may contain several styles. Protected nodes terminate the
        // model request and retain the source color regardless of reordering.
        // Outside a sentence, a space can carry the preceding value's
        // color. It is not a second style for the next translated word.
        if pos >= end && spans[pos].0 == Kind::Text && spans[pos].1.trim().is_empty() {
            parts.push(Part {
                kind: Kind::Text,
                color,
                text: spans[pos].1.to_owned(),
            });
            pos += 1;
            continue;
        }
        if pos >= end {
            end = pos;
            while end < spans.len()
                && (matches!(spans[end].0, Kind::Text | Kind::Color(_))
                    || (integers
                        && end >= protected_until
                        && spans[end].0 == Kind::Number
                        && crate::alignment::contextual_integer(&spans, end)))
            {
                end += 1;
            }
            // A color change for a protected value can follow a space
            // with its own style. Keep both outside the translated phrase.
            let mut boundary = end;
            while boundary > pos {
                match spans[boundary - 1] {
                    (Kind::Color(_), _) => {}
                    (Kind::Text, s) if s.trim().is_empty() => end = boundary - 1,
                    _ => break,
                }
                boundary -= 1;
            }
            let group = &spans[pos..end];
            let mut last = color;
            let mut first = None;
            let mut mixed = false;
            let mut fields = 0;
            let mut numbered = false;
            for &(kind, value) in group {
                if let Kind::Color(c) = kind {
                    last = Some(c);
                } else {
                    numbered |= kind == Kind::Number;
                    if !value.trim().is_empty() {
                        mixed |= *first.get_or_insert(last) != last;
                    }
                    fields += 1;
                }
            }
            if align
                && provider.is_none()
                && (mixed || numbered || split.is_some())
                && let Some(runs) = crate::alignment::styled(doc, engine, group, color, split)
            {
                if runs.is_empty() {
                    return Output::Pending;
                }
                color = last;
                parts.extend(runs);
                pos = end;
                continue;
            }
            if numbered && provider.is_none() {
                // An invalid or unsupported numeric link protects the numbers
                // in this group. Retry the surrounding phrases with normal
                // style alignment instead of translating each color separately.
                protected_until = end;
                end = pos;
                continue;
            }
            // Never translate independent fragments just because styles changed.
            // A string-only backend can display a whole sentence in the native
            // base color. Outgoing text cannot silently lose authored styles.
            if fields > 1 {
                if mixed && (live || engine.preserve_styles()) {
                    return Output::Failed;
                }
                let phrase: String = group
                    .iter()
                    .filter(|(k, _)| matches!(k, Kind::Text | Kind::Number))
                    .map(|(_, v)| *v)
                    .collect();
                if phrase.chars().any(char::is_alphabetic) {
                    let text = match engine.query(phrase.trim(), live) {
                        Answer::Final(value) => format!(
                            "{}{}{}",
                            &phrase[..phrase.len() - phrase.trim_start().len()],
                            value,
                            &phrase[phrase.trim_end().len()..]
                        ),
                        Answer::Failed if numbered => {
                            protected_until = end;
                            end = pos;
                            continue;
                        }
                        Answer::Failed => return Output::Failed,
                        _ => return Output::Pending,
                    };
                    if (mixed || numbered)
                        && let Some(provider) = provider
                    {
                        let mut styles = Vec::new();
                        let mut values = Vec::new();
                        let mut current = color;
                        for &(kind, value) in group {
                            if let Kind::Color(c) = kind {
                                current = Some(c);
                            } else {
                                styles.push((current, kind));
                                values.push(value);
                            }
                        }
                        if let Some(linked) =
                            crate::alignment::present(provider, &values, &text, &styles)
                        {
                            parts.extend(linked);
                            color = last;
                            pos = end;
                            continue;
                        }
                    }
                    if numbered {
                        protected_until = end;
                        end = pos;
                        continue;
                    }
                    parts.push(Part {
                        kind: Kind::Text,
                        color: if mixed { None } else { first.flatten() },
                        text,
                    });
                    color = last;
                    pos = end;
                    continue;
                }
            }
        }
        let (kind, part) = spans[pos];
        pos += 1;
        if let Kind::Color(c) = kind {
            color = Some(c);
        }
        let value = if kind == Kind::Text && part.chars().any(char::is_alphabetic) {
            let leading = &part[..part.len() - part.trim_start().len()];
            match engine.query(part.trim(), live) {
                Answer::Final(text) => format!("{leading}{text}{}", &part[part.trim_end().len()..]),
                Answer::Preview(text) if live => {
                    let mut out = String::new();
                    for v in parts {
                        out.push_str(&v.text);
                    }
                    out.push_str(leading);
                    out.push_str(&text);
                    return Output::Preview(out);
                }
                Answer::Failed => return Output::Failed,
                _ => return Output::Pending,
            }
        } else {
            part.to_owned()
        };
        parts.push(Part {
            kind,
            color,
            text: value,
        });
    }
    Output::Final(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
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
            fn boundary(&mut self, source: u8, doc: &Document) -> Option<usize> {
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
            Some("Обычный перевод")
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
}

// Offline scorer replay also runs without an installed model or CUDA.
#[cfg(test)]
#[path = "score_replay.rs"]
mod score_replay;
