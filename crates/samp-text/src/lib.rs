#![forbid(unsafe_code)]
//! Lossless boundary between server bytes and a Unicode display document.
//! No platform locale, renderer or translation engine is required.

pub mod conversation;
pub mod detection;
pub mod glyphs;
pub mod presentation;
pub mod wrap;

mod codec;
pub use codec::{Error, Page, previews};

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Text,
    Color(u32),
    Tab,
    Newline,
    Command,
    Literal,
    Echo,
    Name,
    Number,
    Control,
}

#[derive(Debug)]
struct Span {
    kind: Kind,
    range: Range<usize>,
}

#[derive(Debug)]
pub struct Document {
    raw: Vec<u8>,
    page: Page,
    text: String,
    spans: Vec<Span>,
    base_paint: Option<glyphs::BasePaint>,
}

impl Document {
    pub fn new(raw: &[u8], page: Page, names: &[&str]) -> Result<Self, Error> {
        Self::decode_with(raw, page, names, Page::decode)
    }

    /// Keep transport bytes even when a source interprets its own font codes.
    /// The caller owns the glyph profile. A profile change must start from raw().
    pub fn decode_with(
        raw: &[u8],
        page: Page,
        names: &[&str],
        decode: impl FnOnce(Page, &[u8]) -> Result<String, Error>,
    ) -> Result<Self, Error> {
        let text = decode(page, raw)?;
        let spans = parse(&text, names);
        Ok(Self {
            raw: raw.to_vec(),
            page,
            text,
            spans,
            base_paint: None,
        })
    }
    /// Parse a UTF-8 renderer buffer with its own literal glyphs.
    pub fn renderer_utf8(raw: &[u8], is_glyph: impl Fn(char) -> bool) -> Result<Self, Error> {
        let page = Page::Utf8;
        let text = page.decode(raw)?;
        let spans = parse_with_literals(&text, &[], is_glyph);
        Ok(Self { raw: raw.to_vec(), page, text, spans, base_paint: None })
    }
    pub fn raw(&self) -> &[u8] {
        &self.raw
    }
    pub fn page(&self) -> Page {
        self.page
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn spans(&self) -> impl Iterator<Item = (Kind, &str)> {
        self.spans
            .iter()
            .map(|s| (s.kind, &self.text[s.range.clone()]))
    }

    /// Scan a visible UTF-8 field with the document parser, without copying
    /// transport bytes or interpreting slashes inside words as commands.
    pub fn command_ranges(text: &str) -> impl Iterator<Item = Range<usize>> {
        parse(text, &[]).into_iter()
            .filter(|s| s.kind == Kind::Command)
            .map(|s| s.range)
    }

    pub fn commands_in(text: &str) -> impl Iterator<Item = &str> {
        Self::command_ranges(text).map(|range| &text[range])
    }

    /// Make a display document for one exact chat echo. The source document
    /// remains available for hover and the transport bytes never change.
    pub fn protect_echo(&self, range: Range<usize>, original: &str) -> Option<Self> {
        self.protect_echoes([(range, original)])
    }

    /// Ranges refer to the unmodified decoded text, in priority order.
    /// Resolve overlaps before copying so restored text is never matched again.
    pub fn protect_echoes<'a>(
        &self,
        candidates: impl IntoIterator<Item = (Range<usize>, &'a str)>,
    ) -> Option<Self> {
        let mut candidates = candidates.into_iter().peekable();
        candidates.peek()?;
        let mut boundary = vec![false; self.text.len() + 1];
        boundary[0] = true;
        for g in graphemes(&self.text) {
            boundary[g.end] = true;
        }
        for span in &self.spans {
            if span.kind != Kind::Text && !span.range.is_empty() {
                boundary[span.range.start + 1..span.range.end].fill(false);
            }
        }
        let mut taken = vec![false; self.text.len()];
        let mut selected = Vec::new();
        let mut size = self.text.len();
        for (range, original) in candidates {
            if range.is_empty() || range.end > self.text.len()
                || !boundary[range.start] || !boundary[range.end]
                || taken[range.clone()].contains(&true)
                || original.is_empty() || original.chars().any(char::is_control)
            {
                continue;
            }
            let next = size - range.len() + original.len();
            if next > 8192 {
                continue;
            }
            size = next;
            taken[range.clone()].fill(true);
            selected.push((range, original));
        }
        if selected.is_empty() {
            return None;
        }
        selected.sort_unstable_by_key(|(r, _)| r.start);
        let mut text = String::with_capacity(size);
        let mut spans = Vec::new();
        let mut append = |kind, s: &str| {
            let start = text.len();
            text.push_str(s);
            spans.push(Span { kind, range: start..text.len() });
        };
        let mut cursor = 0;
        for (range, original) in selected {
            for span in self.overlapping(cursor..range.start) {
                let from = span.range.start.max(cursor);
                let to = span.range.end.min(range.start);
                append(span.kind, &self.text[from..to]);
            }
            // Never introduce a different color state into the suffix.
            let mut inner = parse(original, &[]);
            let colors = |s: &Span| match s.kind {
                Kind::Color(c) => Some(c),
                _ => None,
            };
            let value = if self.overlapping(range.clone()).filter_map(colors)
                .eq(inner.iter().filter_map(colors))
            {
                original
            } else {
                let sent = &self.text[range.clone()];
                inner = parse(sent, &[]);
                sent
            };
            for s in inner {
                let kind = match s.kind {
                    Kind::Color(_) => s.kind,
                    _ => Kind::Echo,
                };
                append(kind, &value[s.range]);
            }
            cursor = range.end;
        }
        for s in self.overlapping(cursor..self.text.len()) {
            append(s.kind, &self.text[s.range.start.max(cursor)..s.range.end]);
        }
        Some(Self { raw: self.raw.clone(), page: self.page, text, spans, base_paint: self.base_paint })
    }

    fn overlapping(&self, range: Range<usize>) -> impl Iterator<Item = &Span> {
        let start = self.spans.partition_point(|s| s.range.end <= range.start);
        self.spans[start..].iter().take_while(move |s| !range.is_empty() && s.range.start < range.end)
    }

    /// Rebuild from original bytes. A failed switch leaves the old view intact.
    pub fn change_page(&mut self, page: Page, names: &[&str]) -> Result<(), Error> {
        let text = page.decode(&self.raw)?;
        self.spans = parse(&text, names);
        self.text = text;
        self.page = page;
        Ok(())
    }
    /// Keep empty rows and trailing cells. CRLF counts as one row boundary.
    pub fn columns(&self) -> Vec<usize> {
        let mut rows = vec![1];
        for (kind, _) in self.spans() {
            match kind {
                Kind::Tab => *rows.last_mut().unwrap() += 1,
                Kind::Newline => rows.push(1),
                _ => {}
            }
        }
        rows
    }
}

/// UTF-8 byte ranges for layout. Call on visible text after removing style nodes.
pub fn graphemes(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    text.grapheme_indices(true).map(|(i, g)| i..i + g.len())
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// Compact command notation is one protected token. Never consume a
// space-separated argument or an incomplete parenthesized expression.
fn command_len(s: &str) -> Option<usize> {
    let identifier = |value: &str| value.len() - value.trim_start_matches(word).len();
    if let Some(body) = s.strip_prefix("(/") {
        let name = identifier(body);
        let tail = body[name..].strip_prefix(')')?;
        let suffix = identifier(tail);
        return (name > 0 && suffix > 0).then_some(3 + name + suffix);
    }
    let body = s.strip_prefix('/')?;
    let name = identifier(body);
    if let Some(group) = body[name..].strip_prefix('(') {
        let n = identifier(group);
        if n > 0 && let Some(tail) = group[n..].strip_prefix(')') {
            // Some help lists print several alternatives before a common suffix.
            // Preserve the authored notation without expanding possible commands.
            let mut rest = tail;
            while let Some(group) = rest.strip_prefix('(') {
                let len = identifier(group);
                if len == 0 { return None; }
                rest = group[len..].strip_prefix(')')?;
            }
            let suffix = identifier(rest);
            return (name > 0 || suffix > 0).then_some(s.len() - rest.len() + suffix);
        }
    }
    (name > 0).then_some(1 + name)
}

/// Expand only the notation of a single complete command for dictionary
/// lookup. A lone group is optional. Neighbouring groups are alternatives.
/// The original document always retains one unexpanded command span.
pub fn command_variants(token: &str) -> Vec<String> {
    if command_len(token) != Some(token.len()) {
        return vec![];
    }
    let Some((head, rest)) = token.split_once('(') else {
        return vec![token.to_owned()];
    };
    let (groups, suffix) = rest.rsplit_once(')').unwrap();
    let mut variants: Vec<_> = groups.split(")(")
        .map(|part| format!("{head}{part}{suffix}"))
        .collect();
    if variants.len() == 1 {
        let base = if head.is_empty() { "/" } else { head };
        variants.push(format!("{base}{suffix}"));
    }
    variants
}

fn token(s: &str, boundary: bool, names: &[&str]) -> Option<(Kind, usize)> {
    let first = s.chars().next()?;
    match first {
        '\r' if s.starts_with("\r\n") => return Some((Kind::Newline, 2)),
        '\r' | '\n' => return Some((Kind::Newline, 1)),
        '\t' => return Some((Kind::Tab, 1)),
        c if c.is_control() => return Some((Kind::Control, c.len_utf8())),
        '{' if s.as_bytes().get(7) == Some(&b'}')
            && s.as_bytes()[1..7].iter().all(u8::is_ascii_hexdigit) =>
        {
            return Some((Kind::Color(u32::from_str_radix(&s[1..7], 16).unwrap()), 8));
        }
        '/' | '(' if boundary => {
            if let Some(n) = command_len(s) {
                return Some((Kind::Command, n));
            }
        }
        _ => {}
    }
    if matches!(first, '>' | '<' | '|' | '[' | ']' | '»' | '«') {
        return Some((Kind::Literal, first.len_utf8()));
    }
    // A navigation key is part of the server UI, even in a Korean translation.
    if boundary && first.is_ascii_uppercase() && s[1..].trim_start_matches(' ').starts_with(">>") {
        return Some((Kind::Literal, 1));
    }
    if boundary
        && let Some(n) = names
            .iter()
            .filter(|n| !n.is_empty() && s.starts_with(**n) && !s[n.len()..].starts_with(word))
            .map(|n| n.len())
            .max()
    {
        return Some((Kind::Name, n));
    }
    if first.is_ascii() && !first.is_ascii_digit() && !matches!(first, '-' | '+' | '$') {
        return None;
    }
    numeric_len(s).map(|len| (Kind::Number, len))
}

// No numeric conversion or locale guess. Preserve sign, precision and
// separators exactly. A bare separator belongs to the surrounding text.
fn numeric_len(text: &str) -> Option<usize> {
    let digit = |c: char| c.is_numeric() && !c.is_alphabetic();
    let currency = |c| matches!(c, '$' | '€' | '£' | '¥' | '₽' | '₴' | '₩' | '₹');
    let mut rest = text;
    if let Some(s) = rest.strip_prefix(['+', '-', '−']) { rest = s; }
    if let Some(s) = rest.strip_prefix(currency) { rest = s; }
    if !rest.starts_with(digit) { return None; }
    loop {
        rest = rest.trim_start_matches(digit);
        let Some(tail) = rest.strip_prefix(['.', ',', ':', '٫', '٬', '\u{a0}', '\u{202f}', '\''])
            .filter(|tail| tail.starts_with(digit)) else { break };
        rest = tail;
    }
    rest = rest.strip_prefix(currency).or_else(|| rest.strip_prefix(['%', '‰', '٪'])).unwrap_or(rest);
    Some(text.len() - rest.len())
}

fn parse(text: &str, names: &[&str]) -> Vec<Span> {
    parse_with_literals(text, names, |_| false)
}

fn parse_with_literals(text: &str, names: &[&str], is_glyph: impl Fn(char) -> bool) -> Vec<Span> {
    let mut out = Vec::new();
    let (mut start, mut pos) = (0, 0);
    while pos < text.len() {
        let rest = &text[pos..];
        let first = rest.chars().next().unwrap();
        let kind_and_len = if is_glyph(first) {
            Some((Kind::Literal, first.len_utf8()))
        } else {
            token(rest, !text[..pos].ends_with(word), names)
        };
        if let Some((kind, len)) = kind_and_len {
            if start < pos {
                out.push(Span {
                    kind: Kind::Text,
                    range: start..pos,
                });
            }
            out.push(Span {
                kind,
                range: pos..pos + len,
            });
            pos += len;
            start = pos;
        } else {
            pos += rest.chars().next().unwrap().len_utf8();
        }
    }
    if start < pos {
        out.push(Span {
            kind: Kind::Text,
            range: start..pos,
        });
    }
    out
}

/// Split only at document boundaries. Never turn a continuation into a command.
pub fn chat_parts(page: Page, text: &str, limit: usize) -> Result<Vec<String>, Error> {
    if text.trim().is_empty() {
        return Ok(vec![]);
    }
    match page.encode_chat(text, limit) {
        Ok(_) => return Ok(vec![text.to_owned()]),
        Err(Error::TooLong) => {}
        Err(e) => return Err(e),
    }
    let doc = Document::new(text.as_bytes(), Page::Utf8, &[])?;
    let mut parts = Vec::new();
    let mut line = String::new();
    let mut color = "";
    for (kind, span) in doc.spans() {
        for word in span.split_inclusive(char::is_whitespace) {
            if page
                .encode_display(&format!("{line}{word}"), limit)
                .is_err()
                && !line.trim().is_empty()
                && line != color
            {
                parts.push(line.trim_end().to_owned());
                line = color.to_owned();
            }
            if matches!(kind, Kind::Color(_)) {
                color = span;
            }
            if kind != Kind::Text {
                line.push_str(word);
                page.encode_chat(&line, limit)?;
                continue;
            }
            for g in word.graphemes(true) {
                if page.encode_display(&format!("{line}{g}"), limit).is_err() {
                    if line.trim().is_empty() || line == color {
                        return Err(Error::TooLong);
                    }
                    parts.push(line.trim_end().to_owned());
                    line = color.to_owned();
                }
                if line == color && !parts.is_empty() && g.trim().is_empty() {
                    continue;
                }
                line.push_str(g);
            }
        }
    }
    if !line.trim().is_empty() {
        parts.push(line);
    }
    for part in &parts {
        page.encode_chat(part, limit)?;
    }
    Ok(parts)
}

#[test]
fn outgoing_boundaries() {
    let parts = chat_parts(Page::Cp949, "안녕하세요 서울역에서 만나요", 12).unwrap();
    assert_eq!(parts.join(" "), "안녕하세요 서울역에서 만나요");
    assert!(parts.iter().all(|p| Page::Cp949.encode_chat(p, 12).is_ok()));
    assert_eq!(
        chat_parts(Page::Cp1251, "{AA44FF}один два", 12).unwrap(),
        ["{AA44FF}один", "{AA44FF}два"]
    );
    assert!(chat_parts(Page::Utf8, "12345 /pay", 5).is_err());
    assert!(chat_parts(Page::Cp1251, "한글", 128).is_err());
}

#[test]
fn menu_key_is_literal() {
    let doc = Document::new("[ Y >> Квесты ]".as_bytes(), Page::Utf8, &[]).unwrap();
    assert!(
        doc.spans()
            .any(|(kind, s)| kind == Kind::Literal && s == "Y")
    );
    assert!(
        doc.spans()
            .any(|(kind, s)| kind == Kind::Text && s.trim() == "Квесты")
    );
}
