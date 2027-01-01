//! GTA display bytes only. No chat, dialog or renderer policy.
//! Profile data adapted from ziggi/rustext (MIT, Sergei Marochkin, 2016).
//! See docs/glyphs.md for the pinned source, attribution and license.

mod recognition;
mod rustext;
pub use recognition::FontSession;

use crate::{Document, Error, Kind, Page, Span, parse};
use std::ops::Range;

/// The same byte can represent several different letters.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct Profile {
    pub name: &'static str,
    pub letters: &'static str,
    pub codes: &'static [u8],
}

const LETTERS: &str = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя*@";
pub const SAN_LTD: Profile = Profile {
    name: "SanLtd",
    letters: LETTERS,
    codes: &rustext::column(0),
};
pub const ONE_C: Profile = Profile {
    name: "OneC",
    letters: LETTERS,
    codes: &rustext::column(1),
};

impl Profile {
    pub fn alternatives(self, byte: u8) -> impl Iterator<Item = char> {
        self.letters
            .chars()
            .zip(self.codes)
            .filter_map(move |(letter, &code)| (code == byte).then_some(letter))
    }

    /// Use None for ties or weak evidence. Only a confirmed profile overrides the default.
    pub fn select(russian_server: bool, confirmed: Option<Self>) -> Option<Self> {
        confirmed.or(russian_server.then_some(SAN_LTD))
    }

    fn candidate(self, bytes: &[u8]) -> Option<String> {
        // SanLtd prints the same undotted glyph for both spellings. Only
        // offer that reading when other distinct slots support the table.
        let mut high = bytes.iter().filter(|b| !b.is_ascii());
        let shared = high.next().is_some_and(|first| high.any(|b| b != first)) && self == SAN_LTD;
        bytes
            .iter()
            .map(|&code| {
                if shared {
                    match code {
                        b'E' => return Some('Е'),
                        b'e' => return Some('е'),
                        _ => {}
                    }
                }
                let mut candidates = self.alternatives(code);
                let first = candidates.next()?;
                candidates.next().is_none().then_some(first)
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Surface {
    TextDraw { font: u8 },
    GameText,
    Menu,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Reading {
    Plain,
    Glyphs,
    Uncertain,
}

pub struct Candidate<'a> {
    /// Offset in the complete unmodified input, for checking nearby evidence.
    pub bytes: Range<usize>,
    pub plain: &'a str,
    /// Table reading, including supported shared slots. None for unresolved ambiguity.
    pub mapped: Option<&'a str>,
}

impl Candidate<'_> {
    /// Conservative default for a Russian server with a selected font table.
    /// An ASCII lookalike or one unusual byte is insufficient evidence.
    pub fn russian_reading(&self) -> Reading {
        let Some(mapped) = self.mapped else {
            return Reading::Uncertain;
        };
        if self.plain.is_ascii() || !mapped.chars().all(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё'))
        {
            return Reading::Uncertain;
        }
        let mut unusual = self.plain.chars().filter(|c| {
            !c.is_ascii()
                && !matches!(
                    c,
                    'А'..='я' | 'ё' | 'Ё' | 'і' | 'І' | 'Ї' | 'ї' | 'Є' | 'є' | 'Ґ' | 'ґ'
                )
        });
        if let Some(first) = unusual.next()
            && unusual.any(|c| c != first)
            && self
                .plain
                .chars()
                .any(|c| c.is_ascii_alphabetic() || !c.is_alphabetic())
        {
            Reading::Glyphs
        } else {
            Reading::Uncertain
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum Representation {
    Text(Reading),
    Control,
}

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Run {
    pub bytes: Range<usize>,
    pub utf8: Range<usize>,
    pub representation: Representation,
}

/// Include the profile and runs alongside the source bytes and page when caching.
/// Rebuild from document.raw() after any change of profile or evidence.
#[derive(Debug)]
pub struct Decoded {
    pub profile: Option<Profile>,
    pub runs: Vec<Run>,
    document: Document,
}

impl Decoded {
    pub(crate) fn menu_label(raw: &[u8]) -> Result<Self, Error> {
        let document = Document::renderer_utf8(raw, |c| {
            matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10fffd}')
                || (c > '\u{ffff}' && !c.is_alphanumeric())
        })?;
        Ok(Self {
            profile: None,
            runs: vec![Run {
                bytes: 0..raw.len(),
                utf8: 0..raw.len(),
                representation: Representation::Text(Reading::Plain),
            }],
            document,
        })
    }

    pub fn document(&self) -> &Document {
        &self.document
    }
}

fn translated_document(
    source: &Document,
    translated: &str,
    max_bytes: usize,
) -> Result<Decoded, Error> {
    if translated.len() > 4096 || translated.chars().count() > max_bytes {
        return Err(Error::TooLong);
    }
    if translated.trim().is_empty() && translated != source.text() {
        return Err(Error::Unrepresentable);
    }
    // UTF-8 keeps model output out of source-font inference. All three
    // supported surfaces share the same control and button grammar.
    let output = decode(
        Surface::GameText,
        translated.as_bytes(),
        Page::Utf8,
        None,
        |_| Reading::Plain,
    )?
    .ok_or(Error::Unrepresentable)?;
    let protected = |(kind, _): &(Kind, &str)| *kind != Kind::Text;
    if !source
        .spans()
        .filter(protected)
        .eq(output.document().spans().filter(protected))
    {
        return Err(Error::Control);
    }
    Ok(output)
}

fn control_bytes(bytes: &mut Vec<u8>, kind: Kind, text: &str) -> Result<(), Error> {
    // In particular, never map a key name or an incomplete ~k~ code.
    if !text.is_ascii()
        || (kind == Kind::Control
            && (text.bytes().any(|b| b.is_ascii_control())
                || !text.ends_with('~')
                || text.len() < 3
                || (text[..3].eq_ignore_ascii_case("~k~") && text.len() < 6)))
    {
        return Err(Error::Control);
    }
    bytes.extend_from_slice(text.as_bytes());
    Ok(())
}

/// Encode one translated field for the original GTA draw call. Use a decoded
/// source document. The output font must be confirmed separately from any
/// guess made when reading the source. The byte limit excludes the final NUL.
/// On error leave the original argument untouched.
pub fn encode_native(
    source: &Document,
    translated: &str,
    confirmed: Option<Profile>,
    max_bytes: usize,
) -> Result<Vec<u8>, Error> {
    let output = translated_document(source, translated, max_bytes)?;
    let confirmed = confirmed.filter(|p| *p == SAN_LTD || *p == ONE_C);
    let mut bytes = Vec::with_capacity(translated.len());
    for (kind, text) in output.document().spans() {
        if kind != Kind::Text {
            control_bytes(&mut bytes, kind, text)?;
            continue;
        }
        // A Cyrillic lookalike can become an ASCII letter in a native font.
        // Do not turn a stray delimiter into a command or a color tag.
        if !text.is_ascii() && text.contains(['/', '{']) {
            return Err(Error::Control);
        }
        for letter in text.chars() {
            if letter.is_ascii() {
                bytes.push(letter as u8);
                continue;
            }
            // Only audited tables may produce native bytes. Neither can
            // generate a new tilde, command or color delimiter from a letter.
            let profile = confirmed.ok_or(Error::Unrepresentable)?;
            let code = profile
                .letters
                .chars()
                .zip(profile.codes)
                .find_map(|(c, &code)| (c == letter).then_some(code))
                .ok_or(Error::Unrepresentable)?;
            bytes.push(code);
        }
    }
    Ok(bytes)
}

/// Encode one translated field as GBK for display paths that convert bytes
/// through the system ANSI code page into a patched Unicode font. This only
/// renders where that conversion produces the intended code points; on error
/// leave the original argument untouched.
pub fn encode_gbk(source: &Document, translated: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
    let output = translated_document(source, translated, max_bytes)?;
    let mut bytes = Vec::with_capacity(translated.len());
    for (kind, text) in output.document().spans() {
        if kind != Kind::Text {
            control_bytes(&mut bytes, kind, text)?;
            continue;
        }
        // Do not turn a stray delimiter into a command or a color tag.
        if !text.is_ascii() && text.contains(['/', '{']) {
            return Err(Error::Control);
        }
        let budget = max_bytes.checked_sub(bytes.len()).ok_or(Error::TooLong)?;
        bytes.extend(Page::Cp936.encode_display(text, budget)?);
    }
    Ok(bytes)
}

// Tilde-delimited GTA codes are indivisible. A key directive owns its argument.
// An incomplete code protects the remaining bytes instead of exposing a key.
fn directive(raw: &[u8]) -> usize {
    let Some(end) = raw[1..].iter().position(|&b| b == b'~').map(|i| i + 2) else {
        return raw.len();
    };
    if raw[..end].eq_ignore_ascii_case(b"~k~") && raw.get(end) == Some(&b'~') {
        return raw[end + 1..]
            .iter()
            .position(|&b| b == b'~')
            .map_or(raw.len(), |i| end + 2 + i);
    }
    end
}

/// Decode one display field or one menu cell. The caller owns session evidence.
/// None leaves a sprite, model preview or unknown font entirely native.
/// Ordinary text is split only for analysis. Each confirmed region is parsed
/// together, so evidence boundaries do not become translation boundaries.
pub fn decode(
    surface: Surface,
    raw: &[u8],
    page: Page,
    profile: Option<Profile>,
    decide: impl FnMut(Candidate<'_>) -> Reading,
) -> Result<Option<Decoded>, Error> {
    decode_with_fonts(surface, raw, page, profile, decide, None)
}

pub(crate) fn decode_with_fonts(
    surface: Surface,
    raw: &[u8],
    page: Page,
    profile: Option<Profile>,
    mut decide: impl FnMut(Candidate<'_>) -> Reading,
    mut fonts: Option<&mut FontSession>,
) -> Result<Option<Decoded>, Error> {
    if matches!(surface, Surface::TextDraw { font: 4.. }) {
        return Ok(None);
    }
    if raw.contains(&0) {
        return Err(Error::Control);
    }
    // A multibyte page must never be split on individual glyph slots.
    let profile = profile.filter(|_| matches!(page, Page::Cp1251 | Page::Cp1252 | Page::Cp1250));
    let mixed = profile.filter(|p| {
        fonts.is_some() || (matches!(*p, SAN_LTD | ONE_C) && raw.iter().any(u8::is_ascii_digit))
    });
    let mut runs = Vec::new();
    let mut text = String::new();
    let mut cursor = 0;
    while cursor < raw.len() {
        let start = text.len();
        let rest = &raw[cursor..];
        let (size, representation) = if rest[0] == b'~' {
            let n = directive(rest);
            text.push_str(&page.decode(&rest[..n])?);
            (n, Representation::Control)
        } else if matches!(surface, Surface::TextDraw { .. })
            && let Some(table) = mixed
            && fonts.is_some()
            && let Some((n, mapped)) = recognition::spaced_label(raw, cursor, table)
        {
            text.push_str(&mapped);
            (n, Representation::Text(Reading::Glyphs))
        } else if let Some(table) = mixed
            && (rest[0].is_ascii_alphanumeric() || !rest[0].is_ascii())
            && let Some((n, mapped)) =
                recognition::recognize(raw, cursor, table, fonts.as_deref_mut())
            && (fonts.is_some()
                || decide(Candidate {
                    bytes: cursor..cursor + n,
                    plain: &page.decode(&rest[..n])?,
                    mapped: Some(&mapped),
                }) == Reading::Glyphs)
        {
            text.push_str(&mapped);
            (n, Representation::Text(Reading::Glyphs))
        } else {
            let word = |b: u8| b.is_ascii_alphabetic() || b >= 128;
            let n = if profile.is_none() {
                rest.iter().position(|&b| b == b'~').unwrap_or(rest.len())
            } else if matches!(rest[0], b'{' | b'/') {
                // Reuse the document grammar before considering ASCII glyphs.
                let end = if rest[0] == b'{' {
                    rest.iter().take(8).take_while(|b| b.is_ascii()).count()
                } else {
                    1 + rest[1..]
                        .iter()
                        .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                        .count()
                };
                let prefix = std::str::from_utf8(&rest[..end]).map_err(|_| Error::InvalidBytes)?;
                crate::token(prefix, true, &[]).map_or(1, |(_, size)| size)
            } else {
                rest.iter()
                    .take_while(|&&b| {
                        !matches!(b, b'~' | b'{' | b'/')
                            && word(b) == word(rest[0])
                            && (mixed.is_none() || b.is_ascii_digit() == rest[0].is_ascii_digit())
                    })
                    .count()
            };
            let bytes = &rest[..n];
            let plain = page.decode(bytes)?;
            let mut reading = Reading::Plain;
            let mut mapped = None;
            if let Some(table) = profile.map(|p| fonts.as_ref().map_or(p, |f| f.fallback()))
                && word(rest[0])
                && bytes.iter().all(|b| table.codes.contains(b))
            {
                mapped = table.candidate(bytes);
                reading = decide(Candidate {
                    bytes: cursor..cursor + n,
                    plain: &plain,
                    mapped: mapped.as_deref(),
                });
                if reading == Reading::Glyphs && mapped.is_none() {
                    reading = Reading::Uncertain;
                }
            }
            text.push_str(if reading == Reading::Glyphs {
                mapped.as_deref().unwrap_or(&plain)
            } else {
                &plain
            });
            (n, Representation::Text(reading))
        };
        runs.push(Run {
            bytes: cursor..cursor + size,
            utf8: start..text.len(),
            representation,
        });
        cursor += size;
    }
    let mut spans = Vec::new();
    let mut plain_start = 0;
    let append = |spans: &mut Vec<Span>, start: usize, end: usize| {
        spans.extend(parse(&text[start..end], &[]).into_iter().map(|span| Span {
            range: start + span.range.start..start + span.range.end,
            kind: span.kind,
        }));
    };
    for run in &runs {
        let kind = match run.representation {
            Representation::Control => Kind::Control,
            Representation::Text(Reading::Uncertain) => Kind::Literal,
            _ => continue,
        };
        append(&mut spans, plain_start, run.utf8.start);
        spans.push(Span {
            kind,
            range: run.utf8.clone(),
        });
        plain_start = run.utf8.end;
    }
    append(&mut spans, plain_start, text.len());
    Ok(Some(Decoded {
        profile,
        runs,
        document: Document {
            raw: raw.to_owned(),
            page,
            text,
            spans,
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    const SURFACES: [Surface; 3] = [
        Surface::TextDraw { font: 1 },
        Surface::GameText,
        Surface::Menu,
    ];

    #[test]
    fn utf8_textdraw_input_is_independent_of_stock_font_coverage() {
        let fields = [
            "~g~Discount~n~~k~~PED_SPRINT~",
            "~g~Скидка~n~~k~~PED_SPRINT~",
            "~g~할인~n~~k~~PED_SPRINT~",
        ];
        for font in 0..=3 {
            for source in fields {
                let raw = source.as_bytes();
                let decoded = decode(
                    Surface::TextDraw { font },
                    raw,
                    Page::Utf8,
                    Some(SAN_LTD),
                    |_| panic!("UTF-8 must bypass glyph inference"),
                )
                .unwrap()
                .unwrap();
                assert!(decoded.profile.is_none());
                let doc = decoded.document();
                assert_eq!(doc.text(), source);
                for target in fields {
                    let output = encode_native(doc, target, None, 800);
                    if target.is_ascii() {
                        assert_eq!(output.unwrap(), target.as_bytes());
                    } else {
                        assert_eq!(output, Err(Error::Unrepresentable));
                    }
                    assert_eq!(doc.raw(), raw);
                }
            }
        }
    }

    #[test]
    fn native_output_requires_a_separate_confirmed_font() {
        for surface in SURFACES {
            let raw = b"~r~Tea~n~~k~~PED_SPRINT~ 20";
            let source = decode(surface, raw, Page::Cp1251, Some(SAN_LTD), |_| {
                Reading::Plain
            })
            .unwrap()
            .unwrap();
            let doc = source.document();
            assert_eq!(
                encode_native(doc, doc.text(), None, raw.len()).unwrap(),
                raw
            );
            let target = "~r~Чай~n~~k~~PED_SPRINT~ 20";
            assert_eq!(
                encode_native(doc, target, None, 128),
                Err(Error::Unrepresentable)
            );
            for (font, glyphs) in [(SAN_LTD, b"\x8da\x9d"), (ONE_C, b"\x82a\x9e")] {
                let result = encode_native(doc, target, Some(font), raw.len()).unwrap();
                let mut expected = raw.to_vec();
                expected[3..6].copy_from_slice(glyphs);
                assert_eq!(result, expected);
                assert_eq!(
                    encode_native(doc, target, Some(font), raw.len() - 1),
                    Err(Error::TooLong)
                );
                assert_eq!(
                    encode_native(doc, "~r~차~n~~k~~PED_SPRINT~ 20", Some(font), 128),
                    Err(Error::Unrepresentable)
                );
            }
            assert_eq!(doc.raw(), raw);
        }
    }

    #[test]
    fn gbk_output_keeps_controls_and_rejects_unmapped_letters() {
        for surface in SURFACES {
            let raw = b"~r~Tea~n~~k~~PED_SPRINT~ 20";
            let source = decode(surface, raw, Page::Cp1251, Some(SAN_LTD), |_| {
                Reading::Plain
            })
            .unwrap()
            .unwrap();
            let doc = source.document();
            let target = "~r~奶茶~n~~k~~PED_SPRINT~ 20";
            let result = encode_gbk(doc, target, 128).unwrap();
            let mut expected = raw.to_vec();
            expected.splice(3..6, Page::Cp936.encode_display("奶茶", 8).unwrap());
            assert_eq!(result, expected);
            // GBK doubles the ideograph bytes; the same char budget still applies.
            assert_eq!(result.len(), raw.len() + 1);
            assert_eq!(encode_gbk(doc, target, 20), Err(Error::TooLong));
            assert_eq!(encode_gbk(doc, "~r~😀~n~~k~~PED_SPRINT~ 20", 128), Err(Error::Unrepresentable));
            assert_eq!(doc.raw(), raw);
        }
        let src = decode(Surface::Menu, "{FF0000}奶茶 {FFFFFF}/ok".as_bytes(), Page::Utf8, None, |_| {
            Reading::Plain
        })
        .unwrap()
        .unwrap();
        assert_eq!(
            encode_gbk(src.document(), "{FF0000}奶茶 {FFFFFF}/go", 128),
            Err(Error::Control)
        );
    }

    #[test]
    fn native_output_rejects_modified_controls_and_incomplete_keys() {
        let raw = b"{FF0000}Press ~k~~PED_SPRINT~\t10\n/ok";
        let src = decode(Surface::Menu, raw, Page::Utf8, None, |_| Reading::Plain)
            .unwrap()
            .unwrap();
        for value in [
            "{FF0000}Press ~k~~PED_JUMP~\t10\n/ok",
            "{00FF00}Press ~k~~PED_SPRINT~\t10\n/ok",
            "{FF0000}Press ~k~~PED_SPRINT~\t11\n/ok",
            "{FF0000}Press ~k~~PED_SPRINT~\t10\n/go",
            "{FF0000}Press ~k~~PED_SPRINT~ 10\n/ok",
            "{FF0000}Press ~k~~PED_SPRINT~\t10\n/ok~n~",
            "{FF0000}Press ~k~~PED_SPRINT~\t10\n/ok\0",
        ] {
            assert_eq!(
                encode_native(src.document(), value, Some(ONE_C), 128),
                Err(Error::Control)
            );
        }
        for raw in [
            "Tea ~k~",
            "Tea ~k~~",
            "Tea ~k~~PED",
            "Tea ~",
            "Tea ~k~~ДВЕРЬ~",
            "{АААААА}Чай",
            "/ААА",
        ] {
            let src = decode(Surface::GameText, raw.as_bytes(), Page::Utf8, None, |_| {
                Reading::Plain
            })
            .unwrap()
            .unwrap();
            assert_eq!(
                encode_native(src.document(), raw, Some(SAN_LTD), 128),
                Err(Error::Control)
            );
        }
    }

    #[test]
    fn alternating_glyph_and_plain_sources_use_current_bytes_only() {
        for surface in SURFACES {
            for (raw, expected) in [
                (&b"~r~\x8da\x9d~w~ OK"[..], "~r~Чай~w~ OK"),
                (b"TAXI SCORE GTA SA", "TAXI SCORE GTA SA"),
                (b"\xd7\xe0\xe9", "Чай"),
                (
                    b"Press ~k~~PED_SPRINT~ ~n~\x8da\x9d",
                    "Press ~k~~PED_SPRINT~ ~n~Чай",
                ),
                (b"{AAAAAA} /OK AA", "{AAAAAA} /OK AA"),
            ] {
                let decoded = decode(
                    surface,
                    raw,
                    Page::Cp1251,
                    Profile::select(true, None),
                    |candidate| candidate.russian_reading(),
                )
                .unwrap()
                .unwrap();
                assert_eq!(decoded.document().text(), expected);
                assert_eq!(decoded.document().raw(), raw);
            }
        }
    }

    #[test]
    fn russian_default_is_not_a_conversion_decision() {
        assert_eq!(Profile::select(false, None), None);
        let preference = Profile::select(true, None);
        assert_eq!(preference, Some(SAN_LTD));
        assert_eq!(Profile::select(true, Some(ONE_C)), Some(ONE_C));
        for surface in SURFACES {
            for input in [
                "OK",
                "TAXI",
                "SCORE",
                "GTA SA",
                "a",
                "AAA",
                "Press ~k~~PED_SPRINT~ to run",
                "Чай",
                "00:23",
                "",
                "42$",
            ] {
                let raw = Page::Cp1251.encode_display(input, 128).unwrap();
                let decoded = decode(surface, &raw, Page::Cp1251, preference, |_| {
                    Reading::Uncertain
                })
                .unwrap()
                .unwrap();
                assert_eq!(decoded.document().text(), input);
                assert_eq!(decoded.document().raw(), raw);
            }
        }
        let plain = decode(Surface::Menu, b"OK", Page::Cp1251, preference, |_| {
            Reading::Plain
        })
        .unwrap()
        .unwrap();
        let held = decode(Surface::Menu, b"OK", Page::Cp1251, preference, |_| {
            Reading::Uncertain
        })
        .unwrap()
        .unwrap();
        assert_ne!(plain.runs, held.runs);
        assert_eq!(plain.document().spans().next().unwrap().0, Kind::Text);
        assert_eq!(held.document().spans().next().unwrap().0, Kind::Literal);
    }

    #[test]
    fn markup_is_never_profile_evidence() {
        let raw = b" {AAAAAA} /OK ~k~~OK~";
        let decoded = decode(
            Surface::Menu,
            raw,
            Page::Cp1251,
            Some(SAN_LTD),
            |_| panic!(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(decoded.document().text().as_bytes(), raw);
        assert!(
            decoded
                .document()
                .spans()
                .any(|(k, _)| k == Kind::Color(0xaaaaaa))
        );
        assert!(decoded.document().spans().any(|(k, _)| k == Kind::Command));
    }

    #[test]
    fn all_surfaces_share_raw_offsets_controls_and_mixed_readings() {
        // Synthetic SanLtd bytes for Чай. The test owns the range evidence.
        let raw = b"~r~\x8da\x9d~w~ OK~n~Press ~k~~PED_SPRINT~ to run 00:59";
        for surface in SURFACES {
            let view = decode(surface, raw, Page::Cp1251, Some(SAN_LTD), |c| {
                if c.bytes == (3..6) {
                    assert_eq!(c.mapped, Some("Чай"));
                    Reading::Glyphs
                } else {
                    assert_eq!(c.plain, "OK");
                    Reading::Plain
                }
            })
            .unwrap()
            .unwrap();
            assert_eq!(
                view.document().text(),
                "~r~Чай~w~ OK~n~Press ~k~~PED_SPRINT~ to run 00:59"
            );
            assert_eq!(view.runs[1].bytes, 3..6);
            assert_eq!(view.runs[1].utf8, 3..9);
            let controls: Vec<_> = view
                .document()
                .spans()
                .filter(|(k, _)| *k == Kind::Control)
                .map(|(_, s)| s)
                .collect();
            assert_eq!(controls, ["~r~", "~w~", "~n~", "~k~~PED_SPRINT~"]);
            assert!(view.document().spans().any(|(k, _)| k == Kind::Number));
            assert_eq!(view.document().raw(), raw);
        }
    }

    #[test]
    fn shared_digit_slots_precede_number_parsing() {
        for surface in SURFACES {
            for table in [SAN_LTD, ONE_C] {
                for word in [
                    "ОРГАНИЗАЦИЯ",
                    "организация",
                    "Организация",
                    "ПРОИЗВОДСТВО",
                    "ПОЛУЧЕНИЕ",
                    "получение",
                    "ВЫБИРАЙТЕ",
                    "выбирайте",
                ] {
                    let bytes: Vec<_> = word
                        .chars()
                        .map(|c| match c {
                            'З' | 'з' => b'3',
                            'Ч' | 'ч' => b'4',
                            'Б' | 'б' => b'6',
                            _ => table.codes[table.letters.chars().position(|v| v == c).unwrap()],
                        })
                        .collect();
                    let raw =
                        [b"~r~".as_slice(), &bytes, b" 33 ", &bytes, b"~n~~k~~KEY3~"].concat();
                    let view = decode(surface, &raw, Page::Cp1251, Some(table), |c| {
                        c.russian_reading()
                    })
                    .unwrap()
                    .unwrap();
                    assert_eq!(
                        view.document().text(),
                        format!("~r~{word} 33 {word}~n~~k~~KEY3~")
                    );
                    assert_eq!(view.document().raw(), raw);
                    assert_eq!(
                        view.document()
                            .spans()
                            .filter(|(k, _)| *k == Kind::Number)
                            .collect::<Vec<_>>(),
                        [(Kind::Number, "33")]
                    );
                    let words: Vec<_> = view
                        .runs
                        .iter()
                        .filter(|run| raw[run.bytes.clone()] == bytes)
                        .collect();
                    assert_eq!(words.len(), 2);
                    for run in words {
                        assert_eq!(&view.document().text()[run.utf8.clone()], word);
                        assert_eq!(run.representation, Representation::Text(Reading::Glyphs));
                    }
                }
            }
        }
    }

    #[test]
    fn ambiguous_numbers_keep_their_original_reading() {
        for raw in [
            b"3 4 6 46 64 33 3.14 13:30 A3B BMW M3 24/7 3D 50% /cmd3 ~k~~KEY3~".as_slice(),
            b"OP\x82AH\x8533A\x89\x85\x95",
            b"OP\x82AH\x853ABC",
            b"OP\x82AH\x853A\x89\x85\x95_1",
            b"OP\x82AH\x853A\x89\x85\x953",
            b"OP\x82AH\x855A\x89\x85\x95",
        ] {
            let view = decode(SURFACES[0], raw, Page::Cp1251, Some(SAN_LTD), |c| {
                c.russian_reading()
            })
            .unwrap()
            .unwrap();
            assert!(
                view.document()
                    .text()
                    .bytes()
                    .filter(u8::is_ascii_digit)
                    .eq(raw.iter().copied().filter(u8::is_ascii_digit))
            );
        }
    }

    #[test]
    fn russian_font_shared_e_slots_require_independent_glyph_evidence() {
        for label in [
            "ОРГАНИЗАЦИЯ",
            "ЖИЛЬЕ",
            "СЕМЬЯ",
            "ПОСЛЕДНЕЕ",
            "ПЕРСОНАЖА",
            "жилье",
        ] {
            let raw: Vec<_> = label
                .chars()
                .map(|c| SAN_LTD.codes[SAN_LTD.letters.chars().position(|v| v == c).unwrap()])
                .collect();
            let decoded = decode(SURFACES[0], &raw, Page::Cp1251, Some(SAN_LTD), |c| {
                c.russian_reading()
            })
            .unwrap()
            .unwrap();
            assert_eq!(decoded.document().text(), label);
            assert_eq!(decoded.document().raw(), raw);
        }
    }

    #[test]
    fn preserve_inverse_collisions_and_redecode_original() {
        assert_eq!(SAN_LTD.alternatives(b'e').collect::<String>(), "её");
        assert_eq!(SAN_LTD.alternatives(b'E').collect::<String>(), "ЕЁ");
        assert_eq!(SAN_LTD.alternatives(b']').next(), Some('*'));
        assert_eq!(SAN_LTD.alternatives(b'|').next(), Some('@'));
        let ambiguous = decode(Surface::Menu, b"e", Page::Cp1251, Some(SAN_LTD), |_| {
            Reading::Glyphs
        })
        .unwrap()
        .unwrap();
        assert_eq!(ambiguous.document().text(), "e");
        assert_eq!(
            ambiguous.document().spans().next().unwrap().0,
            Kind::Literal
        );
        let raw = b"\x82a\x9e";
        let first = decode(Surface::GameText, raw, Page::Cp1251, Some(SAN_LTD), |_| {
            Reading::Uncertain
        })
        .unwrap()
        .unwrap();
        let second = decode(
            Surface::GameText,
            first.document().raw(),
            Page::Cp1251,
            Some(ONE_C),
            |_| Reading::Glyphs,
        )
        .unwrap()
        .unwrap();
        assert_eq!(second.document().text(), "Чай");
        assert_eq!(second.document().raw(), raw);
        assert_ne!(first.profile, second.profile);
    }

    #[test]
    fn unsupported_fonts_and_multibyte_text_bypass_glyphs() {
        for font in 0..=6 {
            let d = decode(
                Surface::TextDraw { font },
                b"texture:icon",
                Page::Cp1251,
                None,
                |_| panic!(),
            )
            .unwrap();
            assert_eq!(d.is_some(), font < 4);
        }
        for page in [Page::Utf8, Page::Cp949] {
            let raw = page.encode_display("~r~안녕~k~~KEY", 128).unwrap();
            let d = decode(Surface::GameText, &raw, page, Some(SAN_LTD), |_| panic!())
                .unwrap()
                .unwrap();
            assert_eq!(d.document().text(), "~r~안녕~k~~KEY");
            assert_eq!(
                d.document().spans().last(),
                Some((Kind::Control, "~k~~KEY"))
            );
            assert!(decode(Surface::Menu, b"\xff", page, None, |_| panic!()).is_err());
        }
    }
}
