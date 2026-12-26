use super::{LETTERS, ONE_C, Profile, SAN_LTD, rustext};

const fn table(name: &'static str, codes: &'static [u8]) -> Profile {
    Profile {
        name,
        letters: LETTERS,
        codes,
    }
}

const TABLES: [Profile; 10] = [
    SAN_LTD,
    ONE_C,
    table("Rush", &rustext::column(2)),
    table("Unknown1", &rustext::column(3)),
    table("Unknown2", &rustext::column(4)),
    table("Unknown3", &rustext::column(5)),
    table("MG", &rustext::column(6)),
    table("Community", &rustext::column(7)),
    table("Ukraine", &rustext::column(8)),
    table("Hungarian", &rustext::column(9)),
];

/// Evidence belongs to one connection. Store byte sets, never player strings.
/// A repeated draw cannot vote twice or evict earlier evidence.
#[derive(Default)]
pub struct FontSession {
    samples: Vec<([u64; 4], u16, bool)>,
    selected: Option<usize>,
    mixed: bool,
}

impl FontSession {
    pub fn fallback(&self) -> Profile {
        TABLES[self.selected.unwrap_or(0)]
    }

    pub fn state(&self) -> (Profile, bool) {
        (self.fallback(), self.mixed)
    }

    fn observe(&mut self, word: &[u8], mask: u16, digits: bool) {
        // Leave room for digit evidence if the first screens only show ordinary words.
        if mask == 0 || self.samples.len() >= 64 || (!digits && self.samples.len() >= 48) {
            return;
        }
        let mut slots = [0u64; 4];
        for &b in word {
            slots[usize::from(b / 64)] |= 1 << (b % 64);
        }
        if self.samples.iter().any(|s| s.0 == slots) {
            return;
        }
        self.samples.push((slots, mask, digits));
        let mut scores = [0u8; TABLES.len()];
        for &(_, matches, _) in &self.samples {
            for (i, score) in scores.iter_mut().enumerate() {
                *score += u8::from(matches & (1 << i) != 0);
            }
        }
        let best = *scores.iter().max().unwrap();
        if best >= 2 && scores.iter().filter(|&&s| s == best).count() == 1 {
            self.selected = scores.iter().position(|&s| s == best);
        }
        let bit = 1 << self.selected.unwrap_or(0);
        self.mixed = self
            .samples
            .iter()
            .filter(|(_, mask, digits)| *digits && mask & bit != 0)
            .count()
            >= 2;
    }
}

// Read all letters in the same case system. A slot with two distinct
// interpretations in that case cannot establish a profile.
fn render_word(profile: Profile, word: &[u8]) -> Option<String> {
    let mut result = String::with_capacity(word.len() * 2);
    for &byte in word {
        let letter = if byte.is_ascii_digit() {
            rustext::DIGITS[(byte - b'0') as usize]?.0
        } else {
            let mut letters = profile.alternatives(byte).filter(|c| c.is_alphabetic());
            let first = letters.next()?;
            for other in letters {
                if !matches!((first, other), ('Е', 'Ё') | ('е', 'ё'))
                    && !first.to_lowercase().eq(other.to_lowercase())
                {
                    return None;
                }
            }
            first
        };
        result.push(letter);
    }
    let mut cases = word
        .iter()
        .zip(result.chars())
        .skip(1)
        .filter(|(b, _)| !b.is_ascii_digit())
        .map(|(_, c)| c.is_uppercase());
    let upper = cases.next()?;
    if cases.any(|v| v != upper)
        || (upper && !word[0].is_ascii_digit() && result.chars().next()?.is_lowercase())
    {
        return None;
    }
    if !upper && word.iter().any(u8::is_ascii_digit) {
        result = word
            .iter()
            .zip(result.chars())
            .map(|(byte, c)| {
                if byte.is_ascii_digit() {
                    c.to_lowercase().next().unwrap()
                } else {
                    c
                }
            })
            .collect();
    }
    Some(result)
}

fn supported(word: &[u8], profile: Profile) -> bool {
    let mut high = word.iter().filter(|b| !b.is_ascii());
    word.len() >= 3
        && high.next().is_some_and(|first| high.any(|b| b != first))
        && render_word(profile, word).is_some()
}

// The native TextDraw font has a second space slot at '_' (glyph 63).
// Both sides must be encoded words. ASCII identifiers and keys stay intact.
pub(super) fn spaced_label(raw: &[u8], start: usize, profile: Profile) -> Option<(usize, String)> {
    if start > 0 && !matches!(raw[start - 1], b' ' | b'~' | b'}') {
        return None;
    }
    let rest = &raw[start..];
    let len = rest
        .iter()
        .take_while(|&&b| !b.is_ascii() || b.is_ascii_alphabetic() || b == b'_')
        .count();
    let label = &rest[..len];
    if !label.contains(&b'_') || rest.get(len).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut text = String::new();
    let mut strong = false;
    for word in label.split(|&b| b == b'_') {
        if word.len() < 3 || word.is_ascii() {
            return None;
        }
        strong |= supported(word, profile);
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&render_word(profile, word)?);
    }
    strong.then_some((len, text))
}

// A weak slot can use evidence from a directly adjacent word in the same
// label. Do not cross controls, punctuation, numeric fields or line breaks.
fn adjacent_evidence(raw: &[u8], start: usize, end: usize, profile: Profile) -> bool {
    let letter = |b: &u8| b.is_ascii_alphabetic() || !b.is_ascii();
    let left = &raw[..start];
    let right = &raw[end..];
    if let Some(left) = left.strip_suffix(b" ") {
        let len = left.iter().rev().take_while(|b| letter(b)).count();
        if supported(&left[left.len() - len..], profile) {
            return true;
        }
    }
    if let Some(right) = right.strip_prefix(b" ") {
        let len = right.iter().take_while(|b| letter(b)).count();
        if supported(&right[..len], profile) {
            return true;
        }
    }
    false
}

pub(super) fn recognize(
    raw: &[u8],
    start: usize,
    fallback: Profile,
    session: Option<&mut FontSession>,
) -> Option<(usize, String)> {
    let attached = |b: &u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'-');
    if start > 0 && attached(&raw[start - 1]) {
        return None;
    }
    let rest = &raw[start..];
    let len = rest
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || !b.is_ascii())
        .count();
    let word = &rest[..len];
    if len < 3 || rest.get(len).is_some_and(attached) {
        return None;
    }
    let digits = word.iter().filter(|b| b.is_ascii_digit()).count();
    if digits == 0 && session.is_none() {
        return None;
    }
    if digits > 0
        && (len < 4
            || len - digits < 3
            || word
                .windows(2)
                .any(|p| p[0].is_ascii_digit() && p[1].is_ascii_digit())
            || word
                .iter()
                .any(|b| b.is_ascii_digit() && rustext::DIGITS[(b - b'0') as usize].is_none()))
    {
        return None;
    }
    let mut high = word.iter().filter(|b| !b.is_ascii());
    let first = high.next();
    let strong = first.is_some_and(|first| high.any(|b| b != first));
    let trusted = session.as_ref().is_some_and(|s| s.mixed);
    // Multiple uses of a single digit can also be a numeric suffix.
    if !trusted && digits > 1 {
        let mut slots = word.iter().filter(|b| b.is_ascii_digit());
        let first = slots.next()?;
        if slots.all(|b| b == first) {
            return None;
        }
    }
    if !strong {
        let table = session.as_ref().map_or(fallback, |s| s.fallback());
        if digits == 0 {
            if first.is_none() || !adjacent_evidence(raw, start, start + len, table) {
                return None;
            }
        } else if !(trusted || (first.is_some() && digits >= 2)) {
            return None;
        }
        return Some((len, render_word(table, word)?));
    }
    let Some(fonts) = session else {
        return Some((len, render_word(fallback, word)?));
    };
    let mut mask = 0u16;
    let mut common = None;
    let mut conflict = false;
    for (i, profile) in TABLES.iter().enumerate() {
        if let Some(mapped) = render_word(*profile, word) {
            mask |= 1 << i;
            if common.as_ref().is_some_and(|v| v != &mapped) {
                conflict = true;
            }
            common = Some(mapped);
        }
    }
    fonts.observe(word, mask, digits > 0);
    let reading = if conflict {
        render_word(fonts.fallback(), word)?
    } else {
        common?
    };
    Some((len, reading))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Page,
        glyphs::{Surface, decode_with_fonts},
    };

    fn bytes(table: Profile, label: &str) -> Vec<u8> {
        label
            .chars()
            .map(|c| {
                table
                    .letters
                    .chars()
                    .position(|v| v == c)
                    .map_or_else(|| u8::try_from(c).unwrap(), |i| table.codes[i])
            })
            .collect()
    }

    fn read(fonts: &mut FontSession, raw: &[u8]) -> String {
        decode_with_fonts(
            Surface::TextDraw { font: 1 },
            raw,
            Page::Cp1251,
            Some(fonts.fallback()),
            |c| c.russian_reading(),
            Some(fonts),
        )
        .unwrap()
        .unwrap()
        .document()
        .text()
        .to_owned()
    }

    #[test]
    fn weak_slots_require_local_evidence_from_the_same_label() {
        for label in ["ПОСЛЕДНЕЕ МЕСТО", "МЕСТО НАЗНАЧЕНИЯ", "ТОЧКА СПАВНА"]
        {
            assert_eq!(
                read(&mut FontSession::default(), &bytes(SAN_LTD, label)),
                label
            );
        }
        for label in ["МЕСТО", "ПОСЛЕДНЕЕ~n~МЕСТО", "ПОСЛЕДНЕЕ 33 МЕСТО"]
        {
            assert!(!read(&mut FontSession::default(), &bytes(SAN_LTD, label)).ends_with("МЕСТО"));
        }
    }

    #[test]
    fn native_space_slot_preserves_controls_and_ascii_identifiers() {
        let raw = bytes(SAN_LTD, "~r~ПОСЛЕДНЕЕ_МЕСТО~n~~k~~PED_SPRINT~");
        assert_eq!(
            read(&mut FontSession::default(), &raw),
            "~r~ПОСЛЕДНЕЕ МЕСТО~n~~k~~PED_SPRINT~"
        );
        assert_eq!(
            read(&mut FontSession::default(), b"TEST_VALUE /cmd_arg"),
            "TEST_VALUE /cmd_arg"
        );
    }

    #[test]
    fn edges_multiple_slots_and_ascii_fallback() {
        let mut fonts = FontSession::default();
        assert_eq!(read(&mut fonts, b"6AHK"), "6AHK");
        for (src, expected) in [
            ("3АКРЫТЬ", "ЗАКРЫТЬ"),
            ("КЛЮ4", "КЛЮЧ"),
            ("6АНК", "БАНК"),
            ("3АДА4А", "ЗАДАЧА"),
            ("3АКА3", "ЗАКАЗ"),
            ("~r~ 3АКРЫТЬ 6АНК 33~n~КЛЮ4", "~r~ ЗАКРЫТЬ БАНК 33~n~КЛЮЧ"),
            ("клю4", "ключ"),
            ("3акрыть", "закрыть"),
        ] {
            assert_eq!(read(&mut fonts, &bytes(SAN_LTD, src)), expected, "{src}");
        }
        let numbers = b"BMW M3 3D 24/7 50% 3 4 6 33 46 64 10:30 /cmd3 ~k~~KEY3~";
        assert_eq!(read(&mut fonts, numbers).as_bytes(), numbers);
        assert_eq!(read(&mut FontSession::default(), b"6AHK"), "6AHK");
    }

    #[test]
    fn connection_profile_requires_independent_evidence() {
        let mut fonts = FontSession::default();
        for _ in 0..100 {
            read(&mut fonts, &bytes(ONE_C, "ТРАНСПОРТ"));
        }
        assert_eq!(fonts.samples.len(), 1);
        assert_eq!(fonts.fallback(), SAN_LTD);
        for src in ["НАСТРОЙКИ", "ИНВЕНТАРЬ", "ОТКРЫТЬ", "ЖИЛЬЁ"] {
            read(&mut fonts, &bytes(ONE_C, src));
        }
        assert_eq!(fonts.fallback(), ONE_C, "{:?}", fonts.samples);
        assert_eq!(read(&mut fonts, &bytes(ONE_C, "КЛЮ4")), "КЛЮЧ");
        assert_eq!(FontSession::default().fallback(), SAN_LTD);
    }
}
