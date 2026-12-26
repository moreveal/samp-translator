use super::*;
use crate::alignment::{AlignmentEngine, Link};
use samp_text::Page;

struct Frozen<'a> {
    src: &'a str,
    dst: &'a str,
    edges: &'a str,
    queries: usize,
    fragment: String,
}

impl Engine for Frozen<'_> {
    fn query(&mut self, text: &str, live: bool) -> Answer<'_> {
        assert!(!live);
        if text != self.src {
            assert!(self.src.contains(text) && !text.chars().any(char::is_numeric));
            self.fragment = text.to_owned();
            return Answer::Final(&self.fragment);
        }
        self.queries += 1;
        Answer::Final(self.dst)
    }
}

impl AlignmentEngine for Frozen<'_> {
    fn links(&self, source: &[&str], target: &str) -> Option<Vec<Link>> {
        if source.concat() != self.src || target != self.dst || source.len() > 32 {
            return None;
        }
        let mut edges = Vec::new();
        for edge in self.edges.split_whitespace().filter(|s| *s != "-") {
            let v = edge
                .split(':')
                .map(str::parse)
                .collect::<Result<Vec<usize>, _>>()
                .ok()?;
            let [a, b, c, d] = <[usize; 4]>::try_from(v).ok()?;
            if self.src.get(a..b)?.is_empty() || target.get(c..d)?.is_empty() {
                return None;
            }
            edges.push((a..b, c..d));
        }
        let mut links = Vec::new();
        for g in samp_text::graphemes(target) {
            let mut mask = 0;
            for (s, t) in &edges {
                if t.start >= g.end || t.end <= g.start {
                    continue;
                }
                if t.start > g.start || t.end < g.end {
                    return None;
                }
                let mut start = 0;
                for (i, field) in source.iter().enumerate() {
                    let end = start + field.len();
                    if start < s.end && s.start < end {
                        mask |= 1 << i;
                    }
                    start = end;
                }
            }
            links.push(Link {
                target: g,
                sources: mask,
            });
        }
        Some(links)
    }
}

fn pixels(text: &str) -> Vec<(char, u32)> {
    let doc = Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap();
    let mut color = 0x123456;
    let mut chars = vec![];
    for (kind, s) in doc.spans() {
        if let Kind::Color(c) = kind {
            color = c;
        } else {
            chars.extend(s.chars().map(|ch| (ch, color)));
        }
    }
    chars
}

#[test]
fn exact_pair_byte_links_replay() {
    let rows = include_str!("../../../../bench/score-replay.tsv");
    assert_eq!(rows.lines().count(), 84);
    for line in rows.lines() {
        let [id, src, dst, input, expected, edges] =
            <[&str; 6]>::try_from(line.split('\t').collect::<Vec<_>>()).unwrap();
        let data = Frozen {
            src,
            dst,
            edges,
            queries: 0,
            fragment: String::new(),
        };
        for surface in [1, 2, 4, 8] {
            for color in ["AA0000", "BB3311"] {
                let marked = input.replace("AA0000", color);
                let doc = Document::new(marked.as_bytes(), Page::Utf8, &[]).unwrap();
                let mut translator = Frozen {
                    fragment: String::new(),
                    ..data
                };
                let out = render_with(&doc, &mut translator, surface, false, Some(&data));
                // Two Korean source fields have an attached counter. Three
                // targets either spell out the value or bind an entire word.
                let attached = matches!(id, "holdout/firefox/29" | "madlad/madlad/29");
                let refused = matches!(
                    id,
                    "pairs/madlad/5" | "holdout/firefox/21" | "madlad/madlad/21"
                );
                assert_eq!(translator.queries, usize::from(!attached), "{id}");
                assert_eq!(!translator.fragment.is_empty(), attached || refused, "{id}");
                if attached || refused {
                    // The fixture echoes fallback fragments without links.
                    // A mixed fragment has no evidence for its individual
                    // words, so only the protected value keeps its style.
                    let fallback = if attached {
                        "{AA0000}사과{123456} {00AA00}3{123456}개를 주세요."
                    } else if id == "pairs/madlad/5" {
                        "Возьми {AA0000}2{123456} билета."
                    } else {
                        "Мне нужно {AA0000}5{123456} минут."
                    };
                    assert_eq!(
                        pixels(&out.tagged(0x123456).unwrap()),
                        pixels(&fallback.replace("AA0000", color)),
                        "{id}"
                    );
                    continue;
                }
                let actual = out.tagged(0x123456).unwrap();
                assert_eq!(
                    pixels(&actual),
                    pixels(&expected.replace("AA0000", color)),
                    "{id} {actual}"
                );
            }
        }
    }
}
