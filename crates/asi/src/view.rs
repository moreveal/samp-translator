use crate::{client::Row, service::Service};
use samp_text::{Document, Kind, Page};
include!(concat!(env!("OUT_DIR"), "/routes.rs"));
pub const PAGES: [(Page, &str); 5] = [
    (Page::Cp1251, "1251 · Кириллица"),
    (Page::Cp1252, "1252 · Западная"),
    (Page::Cp949, "949 · 한국어"),
    (Page::Utf8, "UTF-8"),
    (Page::Cp1250, "Windows-1250"),
];

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct Line(pub Vec<(u32, String)>);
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
pub fn decoded(row: &Row, doc: &Document, service: Option<&mut Service>) -> Line {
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
    use crate::pipeline::{Output, incoming};
    let mut add = |color, kind, part: &str| match kind {
        Kind::Color(_) => {}
        Kind::Tab => line.add(color, "    "),
        Kind::Newline | Kind::Control => line.add(color, " "),
        _ => line.add(color, part),
    };
    // This source supplies only a display slot and prefix. Neither identifies
    // an author or a channel, even when two adjacent prefixes match.
    let turn = samp_text::conversation::Turn::isolated(doc.text());
    if let Some(Output::Final(parts)) = service.map(|s| incoming(doc, s, &turn)) {
        for p in parts {
            add(p.color.unwrap_or(row.color), p.kind, &p.text);
        }
    } else {
        let mut color = row.color;
        for (kind, text) in doc.spans() {
            if let Kind::Color(c) = kind {
                color = c;
            }
            add(color, kind, text);
        }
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
            body: include_bytes!("../../samp-text/tests/fixtures/market.cp1251").to_vec(),
            color: 0xffffff,
            prefix_color: 0,
            stamp: 1,
        };
        let l = line(&r, Page::Cp1251, &[], None);
        assert!(l.0.contains(&(0xcccccc, "/shop".into())));
        assert!(l.0.contains(&(0x99ff66, "500$".into())));
    }
}
