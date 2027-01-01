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
// Two distinct changes give a third example that can disprove a shared
// prefix. Even a confirmed boundary only requests full-sentence alignment.
const CHANGES: u8 = 2;
fn digest<T: Hash>(s: T) -> u64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}
#[derive(Default)]
pub struct Observer {
    pub(crate) templates: crate::pipeline::templates::Templates,
    entries: VecDeque<Pattern>,
    #[cfg(test)]
    disabled: bool,
}
struct Pattern {
    key: u64,
    surface: u16,
    anchor: String,
    shape: Vec<String>,
    previous: Vec<String>,
    changed: Vec<u8>,
    recent: VecDeque<Vec<u64>>,
    seen: Instant,
    behavior: Behavior,
    // Observed correspondence of the constant side, never a translation cache.
    context: Option<u64>,
    dependent: bool,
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
    #[cfg(test)]
    pub(crate) fn disabled() -> Self {
        Self {
            disabled: true,
            ..Default::default()
        }
    }

    // Stable document boundaries take precedence over a changing word count.
    // Find a common boundary from independent versions. Never assume a field count in prose.
    pub fn observe(&mut self, surface: u16, doc: &Document) -> Option<usize> {
        #[cfg(test)]
        if self.disabled {
            return None;
        }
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
                // A restored draft is local display text, not an observation
                // of a recurring server field or a stable template.
                Kind::Echo => return None,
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
        if shape.len() > 32 {
            return None;
        }
        let first = fields.first()?;
        let key = digest((surface, &shape));
        let observation: Vec<_> = fields.iter().map(digest).collect();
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
            if end < p.anchor.len() {
                p.context = None;
                p.dependent = false;
                p.behavior = Behavior::Unknown;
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
                context: None,
                dependent: false,
                shape,
                previous: fields.clone(),
                changed: vec![0; fields.len()],
                recent: VecDeque::new(),
                seen: now,
            }
        };
        if !pattern.recent.contains(&observation) {
            // A new combination of previously seen values is not fresh
            // evidence for either position. Equal values in distinct slots
            // must still have independent histories.
            for (i, n) in pattern.changed.iter_mut().enumerate() {
                if pattern.previous[i] != fields[i]
                    && !pattern.recent.iter().any(|row| row[i] == observation[i])
                {
                    *n = n.saturating_add(1);
                }
            }
            if pattern.recent.len() >= 32 {
                pattern.recent.pop_front();
            }
            pattern.recent.push_back(observation);
            pattern.seen = now;
        }
        // A replay contributes no new evidence. It still replaces the
        // current value, so a different value cannot inherit its behavior.
        if pattern.previous != fields {
            pattern.behavior = Behavior::Unknown;
            pattern.previous = fields;
        }
        let boundary = pattern.anchor.len();
        let split = (!pattern.dependent
            && pattern.changed[0] >= CHANGES
            && boundary < doc.text().len()
            && doc.text().starts_with(&pattern.anchor)
            && doc.text()[boundary..].starts_with(char::is_whitespace))
        .then_some(boundary);
        self.entries.push_back(pattern);
        split
    }
    pub fn aligned(
        &mut self,
        source: &str,
        boundary: usize,
        target: Option<&str>,
        context: &[&str],
    ) {
        if let Some(p) = self.entries.back_mut()
            && p.anchor.len() == boundary
            && p.previous.first().is_some_and(|s| s == source)
        {
            let evidence = behavior(&source[boundary..], target);
            // Preserve observed variation even when agreement changes.
            // A missing anchor or conflicting aligned translation vetoes
            // further adaptive requests for this shape until it expires.
            let fixed = digest(context);
            if target.is_none_or(|s| s.trim().is_empty())
                || context.is_empty()
                || context.iter().all(|s| s.trim().is_empty())
                || p.context.is_some_and(|previous| previous != fixed)
                || (p.behavior != Behavior::Unknown && p.behavior != evidence)
            {
                p.dependent = true;
            }
            p.context = Some(fixed);
            p.behavior = evidence;
        }
    }
}
#[cfg(test)]
#[path = "structure/tests.rs"]
mod tests;
