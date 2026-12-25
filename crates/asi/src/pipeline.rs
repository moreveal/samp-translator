//! A service owns one session, direction and model. The engine receives
//! only decoded natural text or a structured alignment request.
use crate::{service::Service, structure::Observer};
use samp_text::{Document, Kind};

pub enum Answer<'a> {
    Pending,
    Preview(String),
    Final(&'a str),
    Failed,
}
pub trait Engine {
    fn query(&mut self, text: &str, live: bool) -> Answer<'_>;
    fn boundary(&mut self, _source: u8, _doc: &Document) -> Option<usize> {
        None
    }
    fn observer(&mut self) -> Option<&mut Observer> {
        None
    }
    fn alignment(&self) -> bool {
        false
    }
}
impl Engine for Service {
    fn query(&mut self, key: &str, live: bool) -> Answer<'_> {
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
    fn alignment(&self) -> bool {
        !self.shared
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
pub fn render(doc: &Document, engine: &mut impl Engine, source: u8, live: bool) -> Output {
    render_with(doc, engine, source, live, None)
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
    let align =
        engine.alignment() && (!live || !spans.iter().any(|(k, _)| matches!(k, Kind::Color(_))));
    let mut parts: Vec<Part> = Vec::new();
    let mut color = None;
    let mut pos = 0;
    let mut end = 0;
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
                    || (align
                        && spans[end].0 == Kind::Number
                        && crate::alignment::contextual_integer(&spans, end)))
            {
                end += 1;
            }
            // Leave trailing structural spaces for the next iteration.
            while end > pos && spans[end - 1].0 == Kind::Text && spans[end - 1].1.trim().is_empty()
            {
                end -= 1;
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
                && ((mixed && provider.is_none()) || numbered || split.is_some())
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
            // Never translate independent fragments just because styles changed.
            // A string-only backend can display a whole sentence in the native
            // base color. Outgoing text cannot silently lose authored styles.
            if fields > 1 && !numbered {
                if mixed && live {
                    return Output::Failed;
                }
                let phrase: String = group
                    .iter()
                    .filter(|(k, _)| *k == Kind::Text)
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
                        Answer::Failed => return Output::Failed,
                        _ => return Output::Pending,
                    };
                    if mixed && let Some(provider) = provider {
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
    use samp_text::Page;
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
    fn alignment_restores_each_subscribers_base() {
        struct Reordered;
        impl Engine for Reordered {
            fn alignment(&self) -> bool {
                true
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
            fn alignment(&self) -> bool {
                self.0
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
