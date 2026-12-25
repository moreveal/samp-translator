//! Only explicit script evidence can override the selected source.
//! A foreign message may use one additional installed CPU route, never initiate a download.
use crate::{service::Service, view::MODES};
use samp_text::{Document, Kind};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn detect(doc: &Document) -> Option<&'static str> {
    let mut letters = 0;
    let mut hangul = 0;
    let mut cyr = 0;
    let mut uk = false;
    let mut ru = false;
    for (kind, s) in doc.spans().filter(|(k, _)| *k == Kind::Text) {
        debug_assert_eq!(kind, Kind::Text);
        for c in s.chars().filter(|c| c.is_alphabetic()) {
            letters += 1;
            match c {
                '가'..='힣' => hangul += 1,
                'А'..='я' | 'Ё' | 'ё' | 'І' | 'і' | 'ї' | 'Ї' | 'Є' | 'є' | 'ґ' | 'Ґ' =>
                {
                    cyr += 1;
                    uk |= "ЇїЄєҐґІі".contains(c);
                    ru |= "ЁёЪъЫыЭэ".contains(c);
                }
                _ => {}
            }
        }
    }
    if letters >= 4 && letters == hangul {
        Some("ko")
    } else if letters >= 6 && letters == cyr && ru != uk {
        Some(if uk { "uk" } else { "ru" })
    } else {
        None
    }
}
#[derive(Default)]
pub struct Router {
    route: Option<&'static str>,
    service: Option<Service>,
    since: Option<Instant>,
    last: Option<Instant>,
    rev: u64,
}
impl Router {
    pub fn poll(&mut self) -> u64 {
        if let Some(s) = self.service.as_mut() {
            if !s.poll()
                || self
                    .last
                    .is_some_and(|t| t.elapsed() > Duration::from_secs(30))
            {
                self.service = None;
                self.rev += 1;
            } else {
                self.rev = self.rev.max(s.revision + u64::from(s.ready));
            }
        }
        self.rev
    }
    pub fn select<'a>(
        &'a mut self,
        root: &Path,
        mode: usize,
        doc: &Document,
        normal: Option<&'a mut Service>,
    ) -> Option<&'a mut Service> {
        let normal = normal?;
        let (src, dst) = MODES[mode].0.split_once('-')?;
        let Some(lang) = detect(doc) else {
            return Some(normal);
        };
        if lang == dst {
            return None;
        }
        if lang == src || normal.shared {
            return Some(normal);
        }
        let pair = MODES
            .iter()
            .find(|r| r.0.split_once('-') == Some((lang, dst)))?
            .0;
        if self.route != Some(pair) || self.service.is_none() {
            if self
                .since
                .is_some_and(|t| t.elapsed() < Duration::from_secs(30))
            {
                return None;
            }
            self.since = Some(Instant::now());
            self.route = Some(pair);
            self.rev = 0;
            self.service = Service::installed(root.into(), pair);
        }
        self.last = Some(Instant::now());
        self.service.as_mut()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_evidence() {
        for (s, want) in [
            ("[152] {FF0000}공항에서 만나요", Some("ko")),
            ("Где ты сейчас?", Some("ru")),
            ("Ми біля вокзалу", Some("uk")),
            ("ок", None),
            ("gg", None),
            ("Привет", None),
            ("152 🎉", None),
            ("Hello 안녕하세요", None),
            ("/pay 22", None),
        ] {
            assert_eq!(
                detect(&Document::new(s.as_bytes(), samp_text::Page::Utf8, &[]).unwrap()),
                want,
                "{s}"
            );
        }
    }
}
