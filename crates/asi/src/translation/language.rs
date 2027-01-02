//! High-confidence incoming language routing and server identification.
//! A foreign message can use one extra route with the selected provider or installed CPU models.
#[path = "language/identify.rs"]
mod identify;
pub use identify::Evidence;
use crate::{service::Service, view::MODES};
use samp_text::{Document, Kind};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn detect(doc: &Document) -> Option<&'static str> {
    // Match the document boundary used by the translation pipeline, including
    // cosmetic style changes and whitespace before the command.
    if doc
        .spans()
        .find(|(kind, text)| !matches!(kind, Kind::Color(_)) && !text.trim().is_empty())
        .is_some_and(|(_, text)| text.trim_start().starts_with('/'))
    {
        return None;
    }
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
                    // The hard sign is common in Bulgarian as well.
                    ru |= "ЁёЫыЭэ".contains(c);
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
const RETRY_DELAY: Duration = Duration::from_secs(30);

pub enum Route<'a> {
    Translate(&'a mut Service),
    Original,
    RetryAt(Instant),
}

#[derive(Default)]
pub struct Router {
    predictions: identify::Predictions,
    route: Option<&'static str>,
    service: Option<Service>,
    attempts: Vec<(&'static str, Instant)>,
    last: Option<Instant>,
    rev: u64,
}
impl Router {
    pub fn invalidate_paths(&mut self, mask: u16) {
        if let Some(service) = &mut self.service {
            service.invalidate_paths(mask);
        }
    }

    pub fn busy(&self) -> bool {
        self.service.as_ref().is_some_and(|s| s.busy())
    }

    pub fn poll(&mut self) -> u64 {
        if let Some(s) = self.service.as_mut() {
            let before = (s.ready, s.revision);
            if !s.poll()
                || (!s.busy() && self.last.is_some_and(|t| t.elapsed() > Duration::from_secs(30)))
            {
                self.service = None;
                self.rev = self.rev.wrapping_add(1);
            } else if before != (s.ready, s.revision) {
                // A new worker starts its own sequence from zero. Keep the
                // presentation revision monotonic across route replacements.
                self.rev = self.rev.wrapping_add(1);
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
        match self.route_for(root, mode, doc, normal?) {
            Route::Translate(service) => Some(service),
            _ => None,
        }
    }
    pub fn route_for<'a>(
        &'a mut self,
        root: &Path,
        mode: usize,
        doc: &Document,
        normal: &'a mut Service,
    ) -> Route<'a> {
        let Some((src, dst)) = MODES[mode].0.split_once('-') else {
            return Route::Original;
        };
        let Some(lang) = self.predictions.message(doc).or_else(|| detect(doc)) else {
            return Route::Translate(normal);
        };
        // Russian and Ukrainian markers such as ы and і also occur in
        // Belarusian. Preserve the selected direction in that language pair.
        if (src == "be" || dst == "be") && matches!(lang, "ru" | "uk") {
            return Route::Translate(normal);
        }
        if lang == dst {
            return Route::Original;
        }
        if (normal.remote.is_some() && !normal.hub_owner) || lang == src {
            return Route::Translate(normal);
        }
        let Some(pair) = MODES
            .iter()
            .find(|r| r.0.split_once('-') == Some((lang, dst)))
            .map(|r| r.0)
        else {
            return Route::Original;
        };
        if self.route != Some(pair) || self.service.is_none() {
            let now = Instant::now();
            self.attempts
                .retain(|(_, t)| now.duration_since(*t) < RETRY_DELAY);
            // Replaying a chat snapshot must not churn workers. Let a blocked
            // subscriber retry at the same deadline as the route itself.
            if let Some(deadline) = self
                .attempts
                .iter()
                .filter(|(p, _)| *p == pair || (self.service.is_some() && Some(*p) == self.route))
                .map(|(_, start)| *start + RETRY_DELAY)
                .max()
            {
                return Route::RetryAt(deadline);
            }
            self.attempts.push((pair, now));
            self.route = Some(pair);
            self.service = crate::online::alternate(root, pair, normal.remote.is_some());
            if self.service.is_none() {
                return Route::RetryAt(now + RETRY_DELAY);
            }
        }
        self.last = Some(Instant::now());
        self.service
            .as_mut()
            .map_or(Route::Original, Route::Translate)
    }
}
#[cfg(test)]
#[path = "language/tests.rs"]
mod tests;
