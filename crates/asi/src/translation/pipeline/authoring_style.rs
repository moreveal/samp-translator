use super::Part;
use samp_text::{Document, Kind};
use std::{borrow::Cow, ops::Range};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LetterCase {
    LowerInitial,
    Upper,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alphabet {
    Latin,
    Cyrillic,
}

fn alphabet(c: char) -> Option<Alphabet> {
    if !c.is_alphabetic() || !(c.is_uppercase() || c.is_lowercase()) {
        return None;
    }
    match c {
        'A'..='Z' | 'a'..='z' | '\u{00c0}'..='\u{024f}' | '\u{1e00}'..='\u{1eff}' => {
            Some(Alphabet::Latin)
        }
        '\u{0400}'..='\u{052f}' => Some(Alphabet::Cyrillic),
        _ => None,
    }
}

fn plain_phrase(text: &str) -> bool {
    if text.len() > 160 {
        return false;
    }
    let Some(script) = text.chars().next().and_then(alphabet) else {
        return false;
    };
    let letter = |c| alphabet(c) == Some(script);
    let mut count = 0;
    for word in text.trim_end_matches(['.', '!', '?']).split(' ') {
        let word = word.strip_suffix(',').unwrap_or(word);
        if !word.starts_with(letter)
            || !word.ends_with(letter)
            || !word.chars().all(|c| letter(c) || matches!(c, '\'' | '’'))
        {
            return false;
        }
        count += 1;
    }
    count >= 2
}

fn same_width(c: char, mut mapped: impl Iterator<Item = char>) -> Option<char> {
    let candidate = mapped.next()?;
    (mapped.next().is_none()
        && candidate.len_utf8() == c.len_utf8()
        && candidate.len_utf16() == c.len_utf16())
    .then_some(candidate)
}

impl LetterCase {
    fn from_source(text: &str) -> Option<Self> {
        if !plain_phrase(text) {
            return None;
        }
        let letters = || text.chars().filter(|c| c.is_alphabetic());
        if letters().all(|c| c.is_lowercase()) {
            Some(Self::LowerInitial)
        } else if letters().all(|c| c.is_uppercase())
            && text
                .split(' ')
                .all(|word| word.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        {
            Some(Self::Upper)
        } else {
            None
        }
    }

    fn candidate(self, translation: &str) -> Option<String> {
        if !plain_phrase(translation) {
            return None;
        }
        let mut chars = translation.chars();
        let first = chars.next()?;
        let rest = chars.as_str();
        // Keep standalone capitals, acronyms and mixed-case first words.
        if !rest.starts_with(char::is_lowercase) {
            return None;
        }
        match self {
            Self::LowerInitial
                if first.is_uppercase()
                    && !chars
                        .clone()
                        .take_while(|&c| c != ' ')
                        .any(char::is_uppercase) =>
            {
                let mut candidate = String::with_capacity(translation.len());
                candidate.push(same_width(first, first.to_lowercase())?);
                candidate.push_str(rest);
                Some(candidate)
            }
            Self::Upper if !chars.any(char::is_uppercase) => translation
                .chars()
                .map(|c| same_width(c, c.to_uppercase()))
                .collect(),
            _ => None,
        }
    }
}

// Collect one authored phrase independently of color boundaries. A typed
// field or document boundary stops projection of the utterance's style.
fn prose<'a>(spans: impl IntoIterator<Item = (Kind, &'a str)>) -> Option<Cow<'a, str>> {
    let mut text = Cow::Borrowed("");
    for (kind, span) in spans {
        match kind {
            Kind::Text if text.len() + span.len() <= 160 => {
                if text.is_empty() {
                    text = Cow::Borrowed(span);
                } else {
                    text.to_mut().push_str(span);
                }
            }
            Kind::Color(_) => {}
            Kind::Control if samp_text::glyphs::is_paint(span) => {}
            _ => return None,
        }
    }
    Some(text)
}

const END_MARKS: &[char] = &['.', '!', '?', '…', '。', '！', '？', '؟', '۔'];

fn terminal_marks(text: &str) -> Option<Range<usize>> {
    let end = text.trim_end().len();
    let body = text[..end].trim_end_matches(END_MARKS);
    let last = body.split_whitespace().next_back()?;
    if !last.ends_with(char::is_alphabetic) || last.contains(['.', '/', '\\', '@', ':', '_', '#']) {
        return None;
    }
    let marks = &text[body.len()..end];
    // An initial or a short title can own its final period.
    if marks == "." && last.starts_with(char::is_uppercase) && last.chars().count() <= 3 {
        return None;
    }
    Some(body.len()..end)
}

fn transfer_ending(parts: &mut Vec<Part>, range: Range<usize>, mut marks: &str) {
    let mut offset = 0;
    for part in parts.iter_mut().filter(|part| part.kind == Kind::Text) {
        let end = offset + part.text.len();
        let start = range.start.max(offset);
        let stop = range.end.min(end);
        let insert = range.is_empty() && offset < range.start && range.start <= end;
        if start < stop || insert {
            part.text
                .replace_range(start - offset..stop - offset, std::mem::take(&mut marks));
        }
        offset = end;
    }
    parts.retain(|part| part.kind != Kind::Text || !part.text.is_empty());
}

pub(super) fn transfer(doc: &Document, parts: &mut Vec<Part>) {
    let Some(source) = prose(doc.spans()) else {
        return;
    };
    let Some(text) = prose(parts.iter().map(|part| (part.kind, part.text.as_str()))) else {
        return;
    };
    let case = LetterCase::from_source(&source).and_then(|case| case.candidate(&text));
    let ending = terminal_marks(&source)
        .zip(terminal_marks(&text))
        .and_then(|(src, dst)| {
            let marks = &source[src];
            (marks != &text[dst.clone()]).then_some((dst, marks))
        });

    if let Some(projected) = case {
        // Each changed letter occupies the same byte and UTF-16 widths.
        let mut offset = 0;
        for part in parts.iter_mut().filter(|part| part.kind == Kind::Text) {
            let end = offset + part.text.len();
            let run = &projected[offset..end];
            if part.text != run {
                part.text.replace_range(.., run);
            }
            offset = end;
        }
    }
    if let Some((range, marks)) = ending {
        transfer_ending(parts, range, marks);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_lowercase_and_uppercase_phrases_offer_a_hint() {
        assert_eq!(
            LetterCase::from_source("привет, ты где??"),
            Some(LetterCase::LowerInitial)
        );
        assert_eq!(
            LetterCase::from_source("ЗАКРОЙ ДВЕРЬ!"),
            Some(LetterCase::Upper)
        );
        assert_eq!(
            LetterCase::from_source("don't wait here"),
            Some(LetterCase::LowerInitial)
        );
        for text in [
            "ok",
            "No way",
            "me and Alice",
            "в гараж LS",
            "go домой",
            "send 500",
            "/pay here",
            "WAIT /pay",
            "15 $",
            "look_here",
            "U OK",
            "go\nthere",
            "{FFFFFF}stay here",
            "go. stop",
            "赶快返回",
        ] {
            assert_eq!(LetterCase::from_source(text), None, "{text}");
        }
    }

    #[test]
    fn variant_changes_only_casing_and_skips_mixed_targets() {
        assert_eq!(
            LetterCase::LowerInitial.candidate("Come here??").as_deref(),
            Some("come here??")
        );
        assert_eq!(
            LetterCase::LowerInitial
                .candidate("Подойди сюда!")
                .as_deref(),
            Some("подойди сюда!")
        );
        assert_eq!(
            LetterCase::Upper.candidate("Don't go!").as_deref(),
            Some("DON'T GO!")
        );
        for text in [
            "come here",
            "I agree",
            "I'm here",
            "NASA is here",
            "McKay was here",
            "Enter /pay",
            "Pay 500",
            "Say: hi",
            "Run. Stay",
            "SEND IT",
        ] {
            assert_eq!(LetterCase::LowerInitial.candidate(text), None, "{text}");
        }
        assert_eq!(
            LetterCase::LowerInitial
                .candidate("Can I call Uber?")
                .as_deref(),
            Some("can I call Uber?")
        );
        assert_eq!(LetterCase::Upper.candidate("Visit London"), None);
    }

    #[test]
    fn latin_accents_and_cyrillic_use_one_letter_case_mappings() {
        assert_eq!(
            LetterCase::from_source("чиї це ключі"),
            Some(LetterCase::LowerInitial)
        );
        assert_eq!(
            LetterCase::from_source("SAIA DA ESTAÇÃO"),
            Some(LetterCase::Upper)
        );
        assert_eq!(
            LetterCase::LowerInitial.candidate("Їдь далі").as_deref(),
            Some("їдь далі")
        );
        assert_eq!(
            LetterCase::LowerInitial
                .candidate("Ótimo trabalho")
                .as_deref(),
            Some("ótimo trabalho")
        );
        assert_eq!(
            LetterCase::Upper.candidate("Ótimo trabalho").as_deref(),
            Some("ÓTIMO TRABALHO")
        );
        assert_eq!(LetterCase::Upper.candidate("Diese straße"), None);
        assert_eq!(LetterCase::LowerInitial.candidate("İleri git"), None);
    }
}
