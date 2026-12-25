//! Display-only planning for a single incoming entry. No history or send path.
use crate::{Document, Kind, graphemes};

#[derive(Debug)]
pub struct Line<'a> {
    /// An exact slice of the display document, including authored color tags.
    pub tagged: &'a str,
    /// None delegates to the entry's base color.
    pub inherited: Option<u32>,
    /// Only this row receives the original timestamp and prefix.
    pub first: bool,
}

struct Cut {
    visible: usize,
    tagged: usize,
    color: Option<u32>,
    word_end: bool,
}

/// Plan all rows before drawing. The owner keeps one entry ID and hover target
/// for the entire plan. Pass only rows actually reserved for this entry.
///
/// The renderer supplies a monotone fit predicate for a row prefix. It receives
/// the exact tagged slice and its visible text, so client units, timestamps and
/// measured pixel widths are independent of UTF-8 indexing. Return None if the
/// measurement is unavailable. A failed plan must leave the native draw intact.
pub fn plan<'a>(
    body: &'a Document,
    slots: usize,
    mut fits: impl FnMut(&Line<'a>, &str) -> Option<bool>,
) -> Option<Vec<Line<'a>>> {
    if slots == 0 || body.text().chars().any(char::is_control) {
        return None;
    }
    let mut visible = String::new();
    let mut tags = Vec::new();
    for (kind, text) in body.spans() {
        if let Kind::Color(color) = kind {
            tags.push((visible.len(), text.len(), color));
        } else {
            visible.push_str(text);
        }
    }
    if visible.is_empty() {
        return None;
    }
    let first = Line {
        tagged: body.text(),
        inherited: None,
        first: true,
    };
    if fits(&first, &visible)? {
        return Some(vec![first]);
    }
    if slots == 1 {
        return None;
    }

    // Segment after hiding tags, including tags between a base and combining
    // mark. A tag at a break stays with the following grapheme.
    let mut cuts = vec![Cut {
        visible: 0,
        tagged: 0,
        color: None,
        word_end: false,
    }];
    let mut tags = tags.into_iter().peekable();
    let mut color = None;
    let mut extra = 0;
    for range in graphemes(&visible) {
        while let Some((_, size, rgb)) = tags.next_if(|(at, _, _)| *at < range.end) {
            extra += size;
            color = Some(rgb);
        }
        cuts.push(Cut {
            visible: range.end,
            tagged: range.end + extra,
            color,
            word_end: visible[range].ends_with(char::is_whitespace),
        });
    }
    let last = cuts.len() - 1;
    cuts[last].tagged = body.text().len();
    let mut rows = Vec::new();
    let mut start = 0;
    let mut prefer_words = true;
    let mut used_break = false;
    while start < last {
        if rows.len() == slots {
            if !prefer_words || !used_break {
                return None;
            }
            // Word breaks may consume more rows than the renderer reserved.
            // Retry once with the same measurements and hard grapheme cuts.
            prefer_words = false;
            rows.clear();
            start = 0;
        }
        let line = |end: usize| Line {
            tagged: &body.text()[cuts[start].tagged..cuts[end].tagged],
            inherited: cuts[start].color,
            first: start == 0,
        };
        let mut end = start;
        let mut high = last;
        while end < high {
            let mid = end + (high - end).div_ceil(2);
            if fits(&line(mid), &visible[cuts[start].visible..cuts[mid].visible])? {
                end = mid;
            } else {
                high = mid - 1;
            }
        }
        if end == start {
            return None;
        }
        if prefer_words
            && end < last
            && let Some(boundary) = (start + 1..=end).rev().find(|&i| cuts[i].word_end)
        {
            used_break |= end != boundary;
            end = boundary;
        }
        rows.push(line(end));
        start = end;
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Page;

    fn doc(text: &str, page: Page) -> Document {
        let bytes = page.encode_display(text, usize::MAX).unwrap();
        Document::new(&bytes, page, &[]).unwrap()
    }

    #[test]
    fn supplied_units_do_not_depend_on_utf8_offsets() {
        for (page, symbol) in [(Page::Cp1251, "я"), (Page::Cp949, "가"), (Page::Utf8, "👩‍🚀")]
        {
            for n in [143, 144, 145] {
                let input = doc(&symbol.repeat(n), page);
                let lines = plan(&input, 2, |_, s| Some(graphemes(s).count() <= 144)).unwrap();
                assert_eq!(lines.len(), if n > 144 { 2 } else { 1 });
                assert_eq!(lines[0].tagged, symbol.repeat(n.min(144)));
                assert_eq!(
                    lines.iter().map(|l| l.tagged).collect::<String>(),
                    input.text()
                );
            }
        }
        let input = doc(&"한".repeat(73), Page::Cp949);
        let lines = plan(&input, 2, |_, s| {
            Some(input.page().encode_display(s, usize::MAX).ok()?.len() <= 144)
        })
        .unwrap();
        assert_eq!(lines[0].tagged, "한".repeat(72));
        assert_eq!(lines[1].tagged, "한");
    }

    #[test]
    fn measured_rows_keep_styles_prefix_and_word_boundaries() {
        let input = doc("{123456}one two {AABBCC}three", Page::Utf8);
        let lines = plan(&input, 3, |line, s| {
            Some(s.len() + if line.first { 3 } else { 0 } <= 9)
        })
        .unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].first && !lines[1].first);
        assert_eq!(lines[0].tagged, "{123456}one ");
        assert_eq!(lines[1].tagged, "two {AABBCC}three");
        assert_eq!(lines[1].inherited, Some(0x123456));
        assert_eq!(
            plan(&input, 1, |_, s| Some(s.len() <= 13)).unwrap().len(),
            1
        );
        assert!(plan(&input, 1, |line, _| Some(line.tagged.len() <= 13)).is_none());
    }

    #[test]
    fn use_grapheme_boundaries_when_word_breaks_need_an_extra_row() {
        let input = doc("a abcdef", Page::Utf8);
        let width = |_: &Line<'_>, s: &str| Some(s.len() <= 4);
        let short = plan(&input, 2, width).unwrap();
        assert_eq!(short[0].tagged, "a ab");
        assert_eq!(short[1].tagged, "cdef");
        let tall = plan(&input, 3, width).unwrap();
        assert_eq!(tall[0].tagged, "a ");
        assert_eq!(tall.len(), 3);
    }

    #[test]
    fn tags_do_not_split_graphemes() {
        let input = doc("e{FF0000}\u{301}{00FF00}a{FFFFFF}", Page::Utf8);
        let lines = plan(&input, 2, |_, s| Some(graphemes(s).count() <= 1)).unwrap();
        assert_eq!(lines[0].tagged, "e{FF0000}\u{301}");
        assert_eq!(lines[1].inherited, Some(0xff0000));
        assert_eq!(lines[1].tagged, "{00FF00}a{FFFFFF}");
    }

    #[test]
    fn no_partial_draw_on_missing_evidence() {
        let input = doc("long", Page::Utf8);
        assert!(plan(&input, 0, |_, _| panic!()).is_none());
        assert!(plan(&input, 3, |_, s| Some(s.len() <= 1)).is_none());
        assert!(plan(&input, 4, |_, _| Some(false)).is_none());
        assert!(plan(&input, 4, |line, s| line.first.then_some(s.len() <= 1)).is_none());
        assert!(plan(&doc("a\nb", Page::Utf8), 2, |_, _| Some(true)).is_none());
    }
}
