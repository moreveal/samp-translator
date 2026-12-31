//! Internal worker protocol. Only natural text reaches the tokenizer.
//! Each returned run references the source segment that contributed its style.
use crate::pipeline::{Answer, Engine, Part};
use samp_text::{Document, Kind};
pub const ALIGNED: char = '\x1e';
const SEP: char = '\x1f';

fn decode(value: &str, count: usize) -> Option<Vec<(usize, &str)>> {
    let mut result = Vec::new();
    for part in value.split(SEP) {
        let (id, body) = part.split_once(':')?;
        let i = id.parse().ok()?;
        if (i >= count && i != 32) || body.is_empty() || body.chars().any(char::is_control) {
            return None;
        }
        result.push((i, body));
    }
    Some(result)
}

// Color-only replies never bind protected numbers. Validate the entire
// visible translation, including unlinked runs, before sharing a plain answer.
pub fn color_pair(fields: &str, value: &str) -> Option<(String, String)> {
    let count = fields.split(SEP).count();
    if !(2..=32).contains(&count) || value.len() > 4096 {
        return None;
    }
    let runs = decode(value, count)?;
    let target: String = runs.iter().map(|(_, text)| *text).collect();
    if !crate::service::valid_translation(&target) {
        return None;
    }
    intact_graphemes(&target, runs.iter().map(|(_, text)| text.len()))
        .then(|| (fields.replace(SEP, ""), target))
}

fn intact_graphemes(target: &str, mut lengths: impl Iterator<Item = usize>) -> bool {
    let mut boundaries = samp_text::graphemes(target);
    let mut end = 0;
    lengths.all(|len| {
        end += len;
        boundaries.any(|g| g.end == end)
    }) && end == target.len()
}

// Compare the same typed tokens the game parser saw, without numeric conversion.
// Unnumbered idioms can still produce digits in the target language.
fn preserved_numbers(source: &str, target: &str) -> bool {
    if !source.chars().any(char::is_numeric) && !source.contains(['[', ']']) {
        return true;
    }
    let parse = |s: &str| Document::new(s.as_bytes(), samp_text::Page::Utf8, &[]);
    let (Ok(input), Ok(output)) = (parse(source), parse(target)) else { return false };
    let protected = |(k, s): &(Kind, &str)| *k == Kind::Number || (*k == Kind::Literal && matches!(*s, "[" | "]"));
    let mut expected = input.spans().filter(protected).peekable();
    expected.peek().is_none() || expected.eq(output.spans().filter(protected))
}

pub fn validate_llm(key: &str, value: &str) -> bool {
    let Some(fields) = key.strip_prefix(ALIGNED) else {
        return crate::contract::valid_llm_text(key, value) && preserved_numbers(key, value);
    };
    let source: Vec<_> = fields.split(SEP).collect();
    if !(2..=32).contains(&source.len()) || value.len() > crate::contract::LLM_FIELD_BYTES {
        return false;
    }
    let Some(runs) = decode(value, source.len()) else { return false };
    let mut by_source = vec![String::new(); source.len()];
    let mut visible = String::new();
    for (id, text) in runs {
        let Some(part) = by_source.get_mut(id) else { return false };
        part.push_str(text);
        visible.push_str(text);
    }
    let plain = source.concat();
    crate::contract::valid_llm_text(&plain, &visible)
        && preserved_numbers(&plain, &visible)
        && source.iter().zip(by_source).all(|(input, output)| preserved_numbers(input, &output))
}

pub fn validate(key: &str, value: &str) -> bool {
    let count = key.split(SEP).count();
    let Some(runs) = decode(value, count) else {
        return false;
    };
    let Some(source) = key.strip_prefix(ALIGNED) else {
        return false;
    };
    let fields: Vec<_> = source.split(SEP).collect();
    let mut matched = [false; 32];
    if count > matched.len() {
        return false;
    }
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let has_numbers = fields.iter().any(|s| numeric(s));
    let mut visible = String::new();
    for &(id, body) in &runs {
        if id == 32 {
            if has_numbers && body.bytes().any(|b| b.is_ascii_digit()) { return false; }
            visible.push_str(body);
        } else if numeric(fields[id]) {
            if matched[id] || body.trim() != fields[id] {
                return false;
            }
            matched[id] = true;
        } else {
            if has_numbers && body.bytes().any(|b| b.is_ascii_digit()) {
                return false;
            }
            visible.push_str(body);
        }
    }
    if value.len() > 4096
        || fields
            .iter()
            .enumerate()
            .any(|(i, s)| numeric(s) && !matched[i])
    {
        return false;
    }
    crate::service::valid_translation(&visible)
        && (runs.iter().any(|(i, _)| *i == 32) || (runs.iter().any(|(i, _)| *i > 0)
        && (1..count.saturating_sub(1)).all(|i| {
            !fields[i].chars().any(char::is_alphabetic) || runs.iter().any(|(j, _)| i == *j)
        })))
}
// Only isolated integers with language on both sides are eligible. Clocks,
// numeric identifiers attached to text and formatted amounts stay protected.
pub fn contextual_integer(spans: &[(Kind, &str)], i: usize) -> bool {
    if i == 0 || i + 1 >= spans.len() {
        return false;
    }
    fn language(mut chars: impl Iterator<Item = char>) -> bool {
        if !chars.next().is_some_and(char::is_whitespace) {
            return false;
        }
        // A field separator ends the preceding caption. Its letters do not
        // make an isolated value part of a sentence across that separator.
        chars.take_while(|c| !matches!(c, ':' | '：' | '=' | '|' | '\n' | '\t'))
            .any(char::is_alphabetic)
    }
    let adjacent = |v: &&(Kind, &str)| matches!(v.0, Kind::Text | Kind::Color(_));
    fn visible<'a>(v: &(Kind, &'a str)) -> Option<&'a str> {
        (v.0 == Kind::Text).then_some(v.1)
    }
    spans[i].1.bytes().all(|c| c.is_ascii_digit())
        && language(
            spans[..i]
                .iter()
                .rev()
                .take_while(adjacent)
                .filter_map(visible)
                .flat_map(|v| v.chars().rev()),
        )
        && language(
            spans[i + 1..]
                .iter()
                .take_while(adjacent)
                .filter_map(visible)
                .flat_map(str::chars),
        )
}

// A link covers an exact UTF-8 target range. A bit identifies one source
// span in the request. Multiple bits express a merge, zero means unlinked.
// Keep this independent of presentation and never retain attention matrices.
pub(crate) struct Link {
    pub target: std::ops::Range<usize>,
    pub sources: u32,
}

pub(crate) trait AlignmentEngine {
    fn links(&self, source: &[&str], target: &str) -> Option<Vec<Link>>;
}

struct DecoderLinks<'a>(&'a [(usize, String)]);
impl AlignmentEngine for DecoderLinks<'_> {
    fn links(&self, source: &[&str], target: &str) -> Option<Vec<Link>> {
        let mut start = 0;
        let mut links = Vec::new();
        for (index, word) in self.0 {
            let end = start + word.len();
            if (*index != 32 && *index >= source.len()) || *index > 32 || target.get(start..end)? != word {
                return None;
            }
            links.push(Link {
                target: start..end,
                sources: 1u32.checked_shl(*index as u32).unwrap_or(0),
            });
            start = end;
        }
        (start == target.len()).then_some(links)
    }
}

// A provider may emit one link per grapheme. Require each protected integer
// to survive exactly once as a contiguous, unambiguous field in the final pair.
fn validate_numbers(
    links: &mut Vec<Link>,
    source: &[&str],
    target: &str,
    styles: &[(Option<u32>, Kind)],
) -> Option<()> {
    let mut numbers = 0u32;
    for (i, (_, kind)) in styles.iter().enumerate() {
        if *kind == Kind::Number {
            if source[i].is_empty() || !source[i].bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            numbers |= 1 << i;
        }
    }
    for link in links.iter() {
        if link.target.is_empty() || target.get(link.target.clone()).is_none() {
            return None;
        }
    }
    links.dedup_by(|next, prev| {
        if next.sources == prev.sources
            && next.sources & numbers != 0
            && prev.target.end == next.target.start
        {
            prev.target.end = next.target.end;
            true
        } else {
            false
        }
    });
    let mut seen = 0;
    for link in links {
        let mask = link.sources;
        let text = target.get(link.target.clone())?;
        if mask & numbers == 0 {
            if text.chars().any(char::is_numeric) {
                return None;
            }
        } else {
            if !mask.is_power_of_two()
                || seen & mask != 0
                || text.trim() != source[mask.trailing_zeros() as usize]
                || (text.starts_with(|c: char| c.is_ascii_digit())
                    && target[..link.target.start].ends_with(|c: char| c.is_ascii_digit()))
            {
                return None;
            }
            seen |= mask;
        }
    }
    (seen == numbers).then_some(())
}

pub(crate) fn present(
    engine: &dyn AlignmentEngine,
    source: &[&str],
    target: &str,
    styles: &[(Option<u32>, Kind)],
) -> Option<Vec<Part>> {
    if source.len() != styles.len() || source.len() > 32 {
        return None;
    }
    let mut links = engine.links(source, target)?;
    if styles.iter().any(|s| s.1 == Kind::Number) {
        validate_numbers(&mut links, source, target, styles)?;
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut cursor = 0;
    for link in links {
        if link.target.start != cursor || link.target.is_empty() {
            return None;
        }
        let text = target.get(link.target.clone())?;
        let mut mask = link.sources;
        let mut selected = None;
        while mask != 0 {
            let index = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            let style = *styles.get(index)?;
            if style.1 == Kind::Number && link.sources.count_ones() != 1 {
                return None;
            }
            selected = Some(match selected {
                None => style,
                Some(previous) if previous == style => style,
                Some(_) => (None, Kind::Text),
            });
        }
        let (color, kind) = selected.unwrap_or((None, Kind::Text));
        cursor = link.target.end;
        if let Some(last) = parts.last_mut()
            && (last.color, last.kind) == (color, kind)
            && kind == Kind::Text
        {
            last.text.push_str(text);
        } else {
            parts.push(Part {
                color,
                kind,
                text: text.to_owned(),
            });
        }
    }
    if cursor != target.len() {
        return None;
    }
    // Reject a boundary inside a combining sequence or ZWJ emoji.
    intact_graphemes(target, parts.iter().map(|part| part.text.len())).then_some(parts)
}

pub fn styled(
    doc: &Document,
    svc: &mut impl Engine,
    spans: &[(Kind, &str)],
    mut color: Option<u32>,
    split: Option<usize>,
) -> Option<Vec<Part>> {
    let mut styles = Vec::new();
    let mut text = Vec::new();
    for &(k, v) in spans {
        match k {
            Kind::Color(c) => color = Some(c),
            Kind::Text if !v.chars().any(char::is_control) => {
                styles.push((color, k));
                text.push(v);
            }
            Kind::Number => {
                styles.push((color, k));
                text.push(v);
            }
            _ => return None,
        }
    }
    let split = split.filter(|_| text.len() == 1 && text[0] == doc.text());
    if let Some(i) = split
        && let Some((a, b)) = doc.text().split_at_checked(i)
    {
        text = vec![a, b];
        styles.push(styles[0]);
    }
    if !(2..=32).contains(&styles.len())
        || !text
            .iter()
            .any(|field| field.chars().any(char::is_alphabetic))
    {
        return None;
    }
    // Boundary whitespace belongs to the cell, not to the tokenizer's
    // normalized sentence. Keep it with its own source style.
    let last = text.len() - 1;
    let leading = &text[0][..text[0].len() - text[0].trim_start().len()];
    let trailing = &text[last][text[last].trim_end().len()..];
    text[0] = text[0].trim_start();
    text[last] = text[last].trim_end();
    if text[0].is_empty() || text[last].is_empty() {
        return None;
    }
    let key = format!("{ALIGNED}{}", text.join("\x1f"));
    let result = match svc.query(&key, false) {
        Answer::Failed => {
            // A rejected alignment cannot establish independence. Let the
            // ordinary request proceed and stop probing this shape.
            if let Some(i) = split
                && let Some(observer) = svc.observer()
            {
                observer.aligned(doc.text(), i, None, &[]);
            }
            return None;
        }
        Answer::Final(value) => value,
        _ => return Some(Vec::new()),
    };
    let runs: Vec<_> = decode(result, styles.len())?
        .into_iter()
        .map(|(i, v)| (i, v.to_owned()))
        .collect();
    if let Some(i) = split
        && styles.len() == 2
        && styles[0] == styles[1]
        && let Some(observer) = svc.observer()
    {
        let target: String = runs
            .iter()
            .filter(|(index, _)| *index == 1)
            .map(|(_, s)| s.as_str())
            .collect();
        let context: Vec<_> = runs
            .iter()
            .filter(|(index, _)| *index == 0)
            .map(|(_, word)| word.as_str())
            .collect();
        observer.aligned(
            doc.text(),
            i,
            (!target.is_empty()).then_some(target.as_str()),
            &context,
        );
    }
    let target: String = runs.iter().map(|(_, word)| word.as_str()).collect();
    let mut parts = present(&DecoderLinks(&runs), &text, &target, &styles)?;
    if !leading.is_empty() {
        parts.insert(
            0,
            Part {
                kind: Kind::Text,
                color: styles[0].0,
                text: leading.into(),
            },
        );
    }
    if !trailing.is_empty() {
        parts.push(Part {
            kind: Kind::Text,
            color: styles[last].0,
            text: trailing.into(),
        });
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_only_cannot_authorize_numbers_markup_or_broken_graphemes() {
        let fields = "Раз \x1fдва";
        assert_eq!(
            color_pair(fields, "1:Two \x1f32:and \x1f0:one."),
            Some(("Раз два".into(), "Two and one.".into()))
        );
        for bad in [
            "1:Two \x1f0:123",
            "32:{00FF00}word",
            "0:one\x1f1:/cmd",
            "2:unknown",
            "0:e\x1f1:\u{301}",
            "0:👩\x1f1:‍💻",
        ] {
            assert!(color_pair(fields, bad).is_none());
        }
    }
    #[test]
    fn explicit_links_preserve_discontinuity_and_abstain_on_conflict() {
        struct Fixed;
        impl AlignmentEngine for Fixed {
            fn links(&self, _: &[&str], _: &str) -> Option<Vec<Link>> {
                Some(
                    [(0..4, 1), (4..7, 3), (7..11, 1), (11..12, 0)]
                        .into_iter()
                        .map(|(target, sources)| Link { target, sources })
                        .collect(),
                )
            }
        }
        let styles = [(Some(0xff0000), Kind::Text), (Some(0xff00), Kind::Text)];
        let parts = present(&Fixed, &["Выключи", " его."], "Turn it off.", &styles).unwrap();
        assert_eq!(
            crate::pipeline::Output::Final(parts)
                .tagged(0x123456)
                .unwrap(),
            "{FF0000}Turn{123456} it{FF0000} off{123456}."
        );
        for (a, b) in [("e", "\u{301}"), ("👩", "‍💻")] {
            let runs = [(0, a.to_string()), (1, b.to_string())];
            assert!(
                present(
                    &DecoderLinks(&runs),
                    &["one", "two"],
                    &format!("{a}{b}"),
                    &styles
                )
                .is_none()
            );
        }
    }
    #[test]
    fn integer_evidence_must_be_exact_and_unique() {
        let key = "\x1eone \x1f21\x1f items";
        assert!(validate(key, "2:items\x1f1: 21\x1f0: one"));
        for bad in [
            "0:one\x1f1: 22\x1f2: items",
            "0:one\x1f1: 21\x1f1: 21\x1f2: items",
            "0:one\x1f1: 21\x1f2: 99items",
            "0:one 21\x1f2: items",
        ] {
            assert!(!validate(key, bad));
        }
    }
    #[test]
    fn protected_digits_require_separate_complete_links() {
        let styles = [
            (None, Kind::Number),
            (None, Kind::Text),
            (None, Kind::Number),
        ];
        let verify = |text: &str, masks: &[u32]| {
            let mut links = samp_text::graphemes(text)
                .zip(masks)
                .map(|(target, &sources)| Link { target, sources })
                .collect();
            validate_numbers(&mut links, &["21", " and ", "5"], text, &styles)
        };
        assert_eq!(verify("5 21", &[4, 0, 1, 1]), Some(()));
        assert_eq!(verify("21 5", &[1, 1, 2, 4]), Some(()));
        for (text, masks) in [
            ("215", &[1, 1, 4][..]),
            ("21 5", &[1, 1, 0, 6]),
            ("21 5", &[1, 1, 0, 0]),
            ("21 5 5", &[1, 1, 0, 4, 0, 4]),
            ("21 5 9", &[1, 1, 0, 4, 0, 2]),
            ("21 ⑤", &[1, 1, 0, 4]),
            ("21 6", &[1, 1, 0, 4]),
        ] {
            assert_eq!(verify(text, masks), None, "{text}");
        }
    }

    #[test]
    fn reject_invalid_alignment() {
        let key = "\x1eone\x1ftwo";
        assert!(validate(key, "1:two\x1f0: one"));
        for bad in [
            "0:one",
            "1:/cmd\x1f0:one",
            "2:x\x1f0:one",
            "0:{00FF00}\x1f1:two",
        ] {
            assert!(!validate(key, bad));
        }
    }
}
