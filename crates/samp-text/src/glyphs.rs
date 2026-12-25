//! GTA display bytes only. No chat, dialog or renderer policy.
//! Profile data adapted from ziggi/rustext (MIT, Sergei Marochkin, 2016).
//! See docs/glyphs.md for the pinned source, attribution and license.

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
    codes: &[
        65, 128, 139, 130, 131, 69, 69, 132, 136, 133, 134, 75, 135, 77, 72, 79, 140, 80, 67, 143,
        89, 129, 88, 137, 141, 142, 138, 144, 145, 146, 147, 148, 149, 97, 151, 162, 153, 154, 101,
        101, 155, 159, 156, 157, 107, 158, 175, 174, 111, 163, 112, 99, 166, 121, 152, 120, 160,
        164, 165, 161, 167, 168, 169, 170, 171, 172, 93, 124,
    ],
};
pub const ONE_C: Profile = Profile {
    name: "OneC",
    letters: LETTERS,
    codes: &[
        65, 129, 139, 136, 131, 69, 137, 132, 133, 134, 135, 75, 138, 77, 141, 79, 140, 80, 67, 84,
        89, 144, 88, 145, 130, 142, 146, 147, 148, 149, 143, 128, 173, 97, 152, 162, 159, 154, 101,
        160, 155, 156, 157, 158, 107, 161, 109, 164, 111, 163, 112, 99, 116, 121, 167, 120, 168,
        153, 165, 169, 170, 171, 172, 166, 151, 174, 93, 124,
    ],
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

    fn unique(self, bytes: &[u8]) -> Option<String> {
        bytes
            .iter()
            .map(|&code| {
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
    /// None when several letters share a glyph. Never pick the first match.
    pub mapped: Option<&'a str>,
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
    pub fn document(&self) -> &Document {
        &self.document
    }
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
    mut decide: impl FnMut(Candidate<'_>) -> Reading,
) -> Result<Option<Decoded>, Error> {
    if matches!(surface, Surface::TextDraw { font: 4.. }) {
        return Ok(None);
    }
    if raw.contains(&0) {
        return Err(Error::Control);
    }
    // A multibyte page must never be split on individual glyph slots.
    let profile = profile.filter(|_| matches!(page, Page::Cp1251 | Page::Cp1252 | Page::Cp1250));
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
                    .take_while(|&&b| !matches!(b, b'~' | b'{' | b'/') && word(b) == word(rest[0]))
                    .count()
            };
            let bytes = &rest[..n];
            let plain = page.decode(bytes)?;
            let mut reading = Reading::Plain;
            let mut mapped = None;
            if let Some(table) = profile
                && word(rest[0])
                && bytes.iter().all(|b| table.codes.contains(b))
            {
                mapped = table.unique(bytes);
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
