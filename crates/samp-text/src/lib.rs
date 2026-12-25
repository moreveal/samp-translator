#![forbid(unsafe_code)]
//! Lossless boundary between server bytes and a Unicode display document.
//! No platform locale, renderer or translation engine is required.

pub mod conversation;
pub mod glyphs;
pub mod presentation;
pub mod wrap;

use encoding_rs::{EUC_KR, Encoding, UTF_8, WINDOWS_1251, WINDOWS_1252};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Cp1251,
    Cp1252,
    Cp1250,
    Cp949,
    Utf8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidBytes,
    Unrepresentable,
    TooLong,
    Control,
    Command,
}

impl Page {
    fn codec(self) -> &'static Encoding {
        match self {
            Self::Cp1251 => WINDOWS_1251,
            Self::Cp1250 => encoding_rs::WINDOWS_1250,
            Self::Cp1252 => WINDOWS_1252,
            // WHATWG EUC-KR includes the Windows-949 extensions.
            Self::Cp949 => EUC_KR,
            Self::Utf8 => UTF_8,
        }
    }

    pub fn decode(self, raw: &[u8]) -> Result<String, Error> {
        self.codec()
            .decode_without_bom_handling_and_without_replacement(raw)
            .map(|s| s.into_owned())
            .ok_or(Error::InvalidBytes)
    }

    /// Only for a translated, single-line chat draft. Never split or substitute.
    pub fn encode_chat(self, text: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
        if text.trim_start().starts_with('/') {
            return Err(Error::Command);
        }
        if text.chars().any(char::is_control) {
            return Err(Error::Control);
        }
        self.encode_display(text, max_bytes)
    }

    /// Native display buffers can contain table separators, never embedded NUL.
    pub fn encode_display(self, text: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
        if text.contains('\0') {
            return Err(Error::Control);
        }
        let (bytes, _, loss) = self.codec().encode(text);
        if loss || self.decode(&bytes).as_deref() != Ok(text) {
            return Err(Error::Unrepresentable);
        }
        if bytes.len() > max_bytes {
            return Err(Error::TooLong);
        }
        Ok(bytes.into_owned())
    }
}

/// Distinct, strictly decodable previews. No automatic choice on ambiguity.
pub fn previews(raw: &[u8]) -> Vec<(Page, String)> {
    let mut samples = Vec::new();
    for page in [Page::Utf8, Page::Cp1251, Page::Cp1252, Page::Cp949] {
        if let Ok(value) = page.decode(raw)
            && !samples.iter().any(|(_, v)| v == &value)
        {
            samples.push((page, value));
        }
    }
    samples
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Text,
    Color(u32),
    Tab,
    Newline,
    Command,
    Literal,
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
        })
    }
    /// Parse a UTF-8 renderer buffer with its own literal glyphs.
    pub fn renderer_utf8(raw: &[u8], is_glyph: impl Fn(char) -> bool) -> Result<Self, Error> {
        let page = Page::Utf8;
        let text = page.decode(raw)?;
        let spans = parse_with_literals(&text, &[], is_glyph);
        Ok(Self { raw: raw.to_vec(), page, text, spans })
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
    let identifier = |value: &str| {
        value.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count()
    };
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
            if name > 0 {
                return Some(3 + name + n);
            }
            let suffix = identifier(tail);
            return (suffix > 0).then_some(3 + n + suffix);
        }
    }
    (name > 0).then_some(1 + name)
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
        '/' | '(' => {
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
    let bytes = s.as_bytes();
    let mut i = usize::from(matches!(first, '-' | '+' | '$'));
    if bytes.get(i).is_some_and(u8::is_ascii_digit) {
        while i < bytes.len()
            && (bytes[i].is_ascii_digit()
                || (matches!(bytes[i], b'.' | b',' | b':')
                    && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
        {
            i += 1;
        }
        if matches!(bytes.get(i), Some(b'$' | b'%')) {
            i += 1;
        }
        return Some((Kind::Number, i));
    }
    None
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
