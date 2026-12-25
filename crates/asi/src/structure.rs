//! Session-local evidence only. No classification of people, items or commands.
//! A candidate can request alignment. It cannot authorize skipping translation.
use samp_text::{Document, Kind};
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};
const LIMIT: usize = 64;
const TTL: Duration = Duration::from_secs(90);
fn digest<T: Hash>(s: T) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
#[derive(Default)]
pub struct Observer {
    entries: VecDeque<Pattern>,
}
struct Pattern {
    key: u64,
    surface: u8,
    anchor: String,
    shape: Vec<String>,
    previous: Vec<String>,
    changed: Vec<u8>,
    recent: VecDeque<u64>,
    seen: Instant,
    behavior: Behavior,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Behavior {
    Unknown,
    Preserved,
    Translated,
}
pub fn behavior(source: &str, aligned: Option<&str>) -> Behavior {
    match aligned {
        None => Behavior::Unknown,
        Some(v) if v.trim() == source.trim() => Behavior::Preserved,
        Some(_) => Behavior::Translated,
    }
}
impl Observer {
    // Stable document boundaries take precedence over a changing word count.
    // Find a common boundary from independent versions. Never assume a field count in prose.
    pub fn observe(&mut self, surface: u8, doc: &Document) -> Option<usize> {
        let now = Instant::now();
        if doc.text().len() > 1024 || doc.text().trim_start().starts_with('/') {
            return None;
        }
        let mut shape = Vec::new();
        let mut fields = Vec::<String>::new();
        let mut plain = String::new();
        let flush = |shape: &mut Vec<String>, fields: &mut Vec<String>, s: &mut String| {
            if !s.trim().is_empty() {
                shape.push("text".into());
                fields.push(s.trim().to_owned());
            }
            s.clear();
        };
        for (kind, text) in doc.spans() {
            match kind {
                Kind::Text | Kind::Literal | Kind::Name => plain.push_str(text),
                _ => {
                    flush(&mut shape, &mut fields, &mut plain);
                    if kind == Kind::Number {
                        shape.push(text.chars().filter(|c| !c.is_ascii_digit()).collect());
                        fields.push(text.to_string());
                    } else {
                        shape.push(text.into());
                    }
                }
            }
            if shape.len() > 32 {
                return None;
            }
        }
        flush(&mut shape, &mut fields, &mut plain);
        let first = fields.first()?;
        let key = digest((surface, &shape));
        let observation = digest(&fields);
        self.entries.retain(|p| now.duration_since(p.seen) < TTL);
        let candidate = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, p)| {
                p.key == key
                    && p.surface == surface
                    && p.shape == shape
                    && p.previous.len() == fields.len()
            })
            .filter_map(|(i, p)| {
                let end = first
                    .chars()
                    .zip(p.anchor.chars())
                    .take_while(|(a, b)| a == b)
                    .map(|(c, _)| c.len_utf8())
                    .sum::<usize>();
                let boundary = if end == p.anchor.len()
                    && (first.len() == end || first[end..].starts_with(char::is_whitespace))
                {
                    end
                } else {
                    first[..end].rfind(char::is_whitespace)?
                };
                (boundary > 0).then_some((boundary, i))
            })
            .max();
        let mut pattern = if let Some((end, i)) = candidate {
            let mut p = self.entries.remove(i)?;
            if p.changed[0] > 0 && end < p.anchor.len() {
                p.changed[0] = 0;
            }
            p.anchor.truncate(end);
            p
        } else {
            if self.entries.len() >= LIMIT {
                self.entries.pop_front();
            }
            Pattern {
                key,
                surface,
                anchor: first.clone(),
                behavior: Behavior::Unknown,
                shape,
                previous: fields.clone(),
                changed: vec![0; fields.len()],
                recent: VecDeque::new(),
                seen: now,
            }
        };
        if !pattern.recent.contains(&observation) {
            for ((last, next), n) in pattern
                .previous
                .iter()
                .zip(&fields)
                .zip(pattern.changed.iter_mut())
            {
                if last != next {
                    *n = n.saturating_add(1);
                }
            }
            if pattern.recent.len() >= 32 {
                pattern.recent.pop_front();
            }
            pattern.recent.push_back(observation);
            pattern.behavior = Behavior::Unknown;
            pattern.previous = fields;
            pattern.seen = now;
        }
        let boundary = pattern.anchor.len();
        let split = (pattern.changed[0] >= 2
            && boundary < doc.text().len()
            && doc.text().starts_with(&pattern.anchor)
            && doc.text()[boundary..].starts_with(char::is_whitespace))
        .then_some(boundary);
        self.entries.push_back(pattern);
        split
    }
    pub fn aligned(&mut self, source: &str, boundary: usize, target: Option<&str>) {
        if let Some(p) = self.entries.back_mut()
            && p.anchor.len() == boundary
            && p.previous.first().is_some_and(|s| s == source)
        {
            let evidence = behavior(&source[boundary..], target);
            if p.behavior != Behavior::Unknown && p.behavior != evidence {
                p.changed.fill(0);
            }
            p.behavior = evidence;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn doc(s: &str) -> Document {
        Document::new(s.as_bytes(), samp_text::Page::Utf8, &[]).unwrap()
    }
    #[test]
    fn changes_do_not_set_translation_policy() {
        let mut o = Observer::default();
        for _ in 0..100 {
            assert_eq!(o.observe(1, &doc("Вы передали John Smith 500$")), None);
        }
        o.observe(1, &doc("Вы передали moreveal 500$"));
        assert_eq!(o.entries.back().unwrap().changed, [1, 0]);
        o.observe(1, &doc("Вы передали moreveal 1500$"));
        assert_eq!(o.entries.back().unwrap().changed, [1, 1]);
        let input = doc("Вы передали [ABC] Destroyer 3000$");
        let i = o.observe(1, &input).unwrap();
        assert_eq!(&input.text()[i..], " [ABC] Destroyer 3000$");
        assert_eq!(o.entries.back().unwrap().changed, [2, 2]);
        assert!(o.observe(2, &input).is_none());
        for tail in ["деревянную удочку", "железную лопату", "золотое кольцо"]
        {
            o.observe(1, &doc(&format!("Вы получили {tail}")));
        }
        assert!(
            o.observe(1, &doc("Вы получили очень важное сообщение"))
                .is_some()
        );
        assert_eq!(behavior("новое", None), Behavior::Unknown);
        assert_eq!(behavior("one", Some(" one")), Behavior::Preserved);
        assert_eq!(behavior("один", Some("one")), Behavior::Translated);
        assert!(o.observe(1, &doc("Вы получили\tновое")).is_none());
        for i in 0..128 {
            o.observe(1, &doc(&format!("{} changed text", "X".repeat(i + 1))));
        }
        assert!(o.entries.len() <= LIMIT);
    }
}
