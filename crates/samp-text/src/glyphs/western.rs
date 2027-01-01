//! Western GTA font slots in an otherwise single-byte display field. These
//! are glyph indices, independent of the Windows page used by chat.
//! See docs/glyphs.md for the table source and ambiguity policy.

// Slots 0x80..=0xae, in atlas order. Ordinary CP1252 accented letters
// (0xc0 and up) occupy a disjoint range and can occur in the same field.
const LETTERS: [char; 47] = [
    'À', 'Á', 'Â', 'Ä', 'Æ', 'Ç', 'È', 'É', 'Ê', 'Ë', 'Ì', 'Í', 'Î', 'Ï', 'Ò', 'Ó', 'Ô', 'Ö', 'Ù',
    'Ú', 'Û', 'Ü', 'ß', 'à', 'á', 'â', 'ä', 'æ', 'ç', 'è', 'é', 'ê', 'ë', 'ì', 'í', 'î', 'ï', 'ò',
    'ó', 'ô', 'ö', 'ù', 'ú', 'û', 'ü', 'Ñ', 'ñ',
];

// A paint change can separate paired punctuation. A key, line break or
// unrelated control must never supply a closing mark.
fn closes(mut rest: &[u8], mark: u8) -> bool {
    while rest.len() >= 3 && super::is_paint_code(&rest[..3]) {
        rest = &rest[3..];
        let end = rest.iter().position(|&b| b == b'~').unwrap_or(rest.len());
        if rest[..end].contains(&mark) {
            return true;
        }
        rest = &rest[end..];
    }
    false
}

fn alphabetic(c: u8) -> bool {
    c.is_ascii_alphabetic() || (c >= 0xc0 && !matches!(c, 0xd7 | 0xf7))
}

fn undefined(b: u8) -> bool {
    matches!(b, 0x81 | 0x8d | 0x8f | 0x90 | 0x9d)
}

// A CP1252 quote, currency sign or separator can also be a font slot.
// Prefer ordinary typography at its boundaries. No evidence is carried
// to the next string, even when the owner and font are unchanged.
fn slot(bytes: &[u8], i: usize, rest: &[u8], native_word: bool) -> Option<char> {
    let b = bytes[i];
    if !matches!(b, b'^' | 0x80..=0xaf) {
        return None;
    }
    let left = i.checked_sub(1).map_or(0, |j| bytes[j]);
    let right = bytes.get(i + 1).copied().unwrap_or(0);
    let (before, after) = (alphabetic(left), alphabetic(right));
    if matches!(b, b'^' | 0xaf) {
        let (open, close) = if b == b'^' {
            ('¡', b'!')
        } else {
            ('¿', b'?')
        };
        return (!before
            && !left.is_ascii_digit()
            && (bytes[i + 1..].contains(&close) || closes(rest, close)))
        .then_some(open);
    }
    // Undefined CP1252 slots have no competing printable representation.
    // Adjacent accented letters also occur in words with no ASCII letters.
    let adjacent = |v| matches!(v, 0x80..=0xae);
    if undefined(b) || (native_word && matches!(b, 0x86 | 0x97 | 0xa6) && !before && !after) {
        return Some(LETTERS[usize::from(b - 0x80)]);
    }
    if !(before || after || adjacent(left) || adjacent(right))
        || left.is_ascii_digit()
        || right.is_ascii_digit()
    {
        return None;
    }
    match b {
        0x91 | 0x93 if bytes[i + 1..].contains(&(b + 1)) => None,
        0x92 | 0x94 if bytes[..i].contains(&(b - 1)) => None,
        0x92 if before => None, // Apostrophe
        0x85 | 0x94 if !after => None,
        0x96 | 0x97 | 0xa1 | 0xab if !before && !adjacent(left) => None,
        0xa0 if !(before && after) => None,
        _ => LETTERS.get(usize::from(b - 0x80)).copied(),
    }
}

pub(super) fn read(bytes: &[u8], plain: &str, rest: &[u8]) -> Option<String> {
    if !bytes.iter().any(|b| matches!(b, b'^' | 0x80..=0xaf)) {
        return None;
    }
    // The caller has already extracted native directives and key names.
    // CP1252 gives one scalar per source byte, including multibyte UTF-8 output.
    let native_word = bytes.iter().copied().any(undefined)
        || bytes.windows(3).any(|w| {
            alphabetic(w[0]) && matches!(w[1], 0x97..=0x9f | 0xa2..=0xae) && alphabetic(w[2])
        });
    let mut mapped = None;
    for (i, (at, c)) in plain.char_indices().enumerate() {
        if let Some(glyph) = slot(bytes, i, rest, native_word) {
            mapped
                .get_or_insert_with(|| plain[..at].to_owned())
                .push(glyph);
        } else if let Some(value) = &mut mapped {
            value.push(c);
        }
    }
    mapped
}

#[cfg(test)]
mod tests {
    use crate::{Document, Page, glyphs::*};

    #[test]
    fn both_surfaces_accept_native_and_ordinary_latin_in_one_document() {
        let raw = b"^M\x98s! ~g~C\x9esped~w~ /help ~k~~PED_SPRINT~ ~n~C\xe9sped \xa1Hola! \xafQu\x9e? Espa\xaeol";
        for surface in [
            Surface::GameText,
            Surface::TextDraw { font: 0 },
            Surface::TextDraw { font: 3 },
        ] {
            let d = decode(surface, raw, Page::Cp1252, None, |_| panic!())
                .unwrap()
                .unwrap();
            assert_eq!(
                d.document().text(),
                "¡Más! ~g~Césped~w~ /help ~k~~PED_SPRINT~ ~n~Césped ¡Hola! ¿Qué? Español"
            );
            assert_eq!(d.document().raw(), raw);
            assert!(
                d.runs
                    .iter()
                    .any(|r| r.representation == Representation::Text(Reading::Glyphs))
            );
            assert!(
                d.document()
                    .spans()
                    .any(|(k, s)| k == crate::Kind::Command && s == "/help")
            );
            for run in &d.runs {
                assert!(d.document().text().get(run.utf8.clone()).is_some());
                assert!(raw.get(run.bytes.clone()).is_some());
            }
        }
        let chat = Document::new(raw, Page::Cp1252, &[]).unwrap();
        assert!(chat.text().contains("Cžsped"));
        let menu = decode(Surface::Menu, raw, Page::Cp1252, None, |_| panic!())
            .unwrap()
            .unwrap();
        assert_eq!(menu.document().text(), chat.text());
    }

    #[test]
    fn slots_do_not_consume_controls_currency_or_normal_punctuation() {
        let plain = "«Sí» “Café” don’t 2^3, ¡Hola! ¿Qué? 10€ 3–4 ~k~~AžB~";
        let bytes = Page::Cp1252.encode_display(plain, 240).unwrap();
        let d = decode(Surface::GameText, &bytes, Page::Cp1252, None, |_| panic!())
            .unwrap()
            .unwrap();
        assert_eq!(d.document().text(), plain);
        let utf8 = decode(
            Surface::GameText,
            plain.as_bytes(),
            Page::Utf8,
            None,
            |_| panic!(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(utf8.document().text(), plain);
        for (src, value) in [
            (&b"Stra\x96e f\xacr \x91l"[..], "Straße für Öl"),
            (b"Cr\x9dme br\xabl\x9ee", "Crème brûlée"),
            (b"citt\x97 pi\xa9", "città più"),
            (
                b"\x8fnix cami\xa6n veh\xa2culo m\xaasica",
                "Ónix camión vehículo música",
            ),
            (
                b"^Pulsa ~g~ENTER~w~! \xafQu\x9e ~r~pasa~w~?",
                "¡Pulsa ~g~ENTER~w~! ¿Qué ~r~pasa~w~?",
            ),
            (b"^Texto~n~! ^Otro~k~~KEY!~", "^Texto~n~! ^Otro~k~~KEY!~"),
            (b"\x86 gi\x97 arrivato, \x9d qui", "È già arrivato, è qui"),
        ] {
            let d = decode(Surface::GameText, src, Page::Cp1252, None, |_| panic!())
                .unwrap()
                .unwrap();
            assert_eq!(d.document().text(), value);
        }
    }
}
