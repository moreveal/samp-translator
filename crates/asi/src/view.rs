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
    pub fn one(c: u32, v: &str) -> Self {
        Self(vec![(c, v.into())])
    }
}
pub fn line(row: &Row, page: Page, names: &[&str], mut service: Option<&mut Service>) -> Line {
    let mut line = Line::default();
    if !row.prefix.is_empty() {
        line.add(
            row.prefix_color,
            &page.decode(&row.prefix).unwrap_or_else(|_| "�".into()),
        );
        line.add(0x9caec2, ": ");
    }
    let Ok(doc) = Document::new(&row.body, page, names) else {
        return Line::one(0xffbb75, "Не удалось прочитать строку · смените кодировку");
    };
    if let Some(svc) = service.as_deref_mut()
        && let Some(runs) = crate::alignment::styled(&doc, svc)
    {
        if runs.is_empty() {
            service = None;
        } else {
            for (color, v) in runs {
                line.add(color.unwrap_or(row.color), &v);
            }
            return line;
        }
    }
    let mut color = row.color;
    let command = doc.text().trim_start().starts_with('/');
    for (kind, part) in doc.spans() {
        match kind {
            Kind::Color(c) => color = c,
            Kind::Tab => line.add(color, "    "),
            Kind::Newline | Kind::Control => line.add(color, " "),
            Kind::Text
                if !command && part.chars().any(char::is_alphabetic) && service.is_some() =>
            {
                let key = part.trim();
                let svc = service.as_deref_mut().unwrap();
                svc.request(key);
                line.add(color, &part[..part.len() - part.trim_start().len()]);
                line.add(color, svc.cache.get(key).map_or(key, String::as_str));
                line.add(color, &part[part.trim_end().len()..]);
            }
            _ => line.add(color, part),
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
