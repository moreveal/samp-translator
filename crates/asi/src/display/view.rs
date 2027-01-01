use crate::{client::Row, pipeline::Part, service::Service};
use samp_text::{Document, Kind};
#[cfg(test)]
use samp_text::Page;
include!(concat!(env!("OUT_DIR"), "/routes.rs"));
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Line(pub Vec<(u32, String)>);

// Each reply refreshes the whole chat. Retain completed bodies on their
// service so a history larger than the fragment cache can still converge.
// The current row supplies the prefix and base color on every redraw.
#[derive(Default)]
pub(crate) struct History {
    bodies: std::collections::HashMap<u64, Body>,
    pub(crate) delivery: Option<u64>,
    pub(crate) provisional: bool,
    clock: u64,
}

struct Body {
    source: String,
    spans: Vec<(Kind, usize)>,
    parts: Vec<Part>,
    used: u64,
}

impl History {
    fn get(&mut self, id: u64, doc: &Document) -> Option<&[Part]> {
        let body = self.bodies.get_mut(&id)?;
        if body.source != doc.text() { return None; }
        if !doc
            .spans()
            .map(|(k, s)| (k, s.len()))
            .eq(body.spans.iter().copied())
        {
            return None;
        }
        self.clock = self.clock.wrapping_add(1);
        body.used = self.clock;
        Some(&body.parts)
    }

    fn remember(&mut self, id: u64, doc: &Document, parts: Vec<Part>) {
        let spans: Vec<_> = doc.spans().map(|(k, s)| (k, s.len())).collect();
        let bytes = doc.text().len()
            + spans.capacity() * size_of::<(Kind, usize)>()
            + parts.capacity() * size_of::<Part>()
            + parts.iter().map(|p| p.text.capacity()).sum::<usize>();
        if bytes > 8192 {
            return;
        }
        if self.bodies.len() >= crate::client::KEEP
            && !self.bodies.contains_key(&id)
            && let Some(old) = self
                .bodies
                .iter()
                .min_by_key(|(id, b)| if self.delivery.is_some() { **id } else { b.used })
                .map(|(id, _)| *id)
        {
            self.bodies.remove(&old);
        }
        self.clock = self.clock.wrapping_add(1);
        self.bodies.insert(
            id,
            Body {
                source: doc.text().into(),
                spans,
                parts,
                used: self.clock,
            },
        );
    }
}

impl Line {
    pub fn add(&mut self, c: u32, v: &str) {
        if !v.is_empty() {
            self.0.push((c, v.into()));
        }
    }
}
#[cfg(test)]
pub fn line(row: &Row, page: Page, names: &[&str], service: Option<&mut Service>) -> Line {
    let doc = Document::new(&row.body, page, names).unwrap();
    decoded(row, &doc, service)
}
pub(crate) fn decoded_prefix(row: &Row, doc: &Document) -> Line {
    let mut line = Line::default();
    if !row.prefix.is_empty() {
        line.add(
            row.prefix_color,
            &doc.page()
                .decode(&row.prefix)
                .unwrap_or_else(|_| "�".into()),
        );
        line.add(0x9caec2, ": ");
    }
    line
}
pub fn decoded(row: &Row, doc: &Document, service: Option<&mut Service>) -> Line {
    let mut line = decoded_prefix(row, doc);
    use crate::pipeline::{Output, incoming};
    let mut add = |color, kind, part: &str| match kind {
        Kind::Color(_) => {}
        Kind::Tab => line.add(color, "    "),
        Kind::Newline | Kind::Control => line.add(color, " "),
        _ => line.add(color, part),
    };
    // This source supplies only a display slot and prefix. Neither identifies
    // an author or a channel, even when two adjacent prefixes match.
    if let Some(service) = service {
        let mut display = |parts: &[Part]| {
            for p in parts {
                add(p.color.unwrap_or(row.color), p.kind, &p.text);
            }
        };
        // Preserve old deliveries on redraw. A new native delivery of the
        // same bytes must pass through the contextual lookup again.
        let id = service.history.delivery.unwrap_or(u64::from(row.slot));
        if service.fresh || crate::memory::retry_chat(doc) {
            service.history.bodies.remove(&id);
        }
        if let Some(parts) = service.history.get(id, doc) {
            display(parts);
            return line;
        }
        service.history.provisional = false;
        if let Some(path) = service.paths.get_mut(&1) {
            path.history.provisional = false;
        }
        let turn = samp_text::conversation::Turn::isolated(doc.text());
        if let Output::Final(parts) = incoming(doc, service, &turn) {
            display(&parts);
            if !service.history.provisional
                && !service.paths.get(&1).is_some_and(|p| p.history.provisional)
            {
                service.history.remember(id, doc, parts);
            }
            return line;
        }
    }
    let mut color = row.color;
    for (kind, text) in doc.spans() {
        if let Kind::Color(c) = kind {
            color = c;
        }
        add(color, kind, text);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn market() {
        let r = Row {
            slot: 0,
            prefix: vec![],
            body: include_bytes!("../../../samp-text/tests/fixtures/market.cp1251").to_vec(),
            color: 0xffffff,
            prefix_color: 0,
            stamp: 1,
        };
        let l = line(&r, Page::Cp1251, &[], None);
        assert!(l.0.contains(&(0xcccccc, "/shop".into())));
        assert!(l.0.contains(&(0x99ff66, "500$".into())));
    }
}
