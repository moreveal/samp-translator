//! Cache verified model answers, never a formatted output template. Replaying
//! a typed document reuses source values, control bytes and paint for this draw.
use super::Surface;
use crate::pipeline::{self, Answer, Engine, Output};
use samp_text::{Document, Kind, Page};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, RwLock};

// Keep only completed model queries. The draw thread reruns the same typed
// renderer with no worker access, so the current document supplies all values
// and colors. An unseen phrase or contextual number still takes the full path.
// Reserve up to one eighth of a service's answer slots per drawing route.
const QUERIES: usize = crate::service::ANSWER_COUNT / 8;
pub(super) const MAX_DYNAMIC: usize = 1024;
static WARM: LazyLock<RwLock<HashMap<u16, Warm>>> = LazyLock::new(Default::default);

pub(super) fn clear_route(kind: Surface) {
    if let Ok(mut warm) = WARM.write() {
        warm.remove(&kind.route());
    }
}

pub(super) fn clear_replay() {
    if let Ok(mut warm) = WARM.write() {
        warm.clear();
    }
}

#[derive(Default)]
pub(crate) struct Warm {
    epoch: u32,
    preserve_styles: bool,
    languages: (String, String),
    align: pipeline::Alignment,
    // None records a rejected alignment. A warm replay must reach the
    // successful whole-phrase fallback without waiting for another probe.
    answers: HashMap<Arc<str>, Option<String>>,
    order: VecDeque<Arc<str>>,
}

impl Engine for &Warm {
    fn query(&mut self, key: &str, _: bool) -> Answer<'_> {
        match self.answers.get(key) {
            Some(Some(value)) => Answer::Final(value),
            Some(None) => Answer::Failed,
            None => Answer::Pending,
        }
    }
    fn alignment(&self) -> pipeline::Alignment {
        self.align
    }
    fn preserve_styles(&self) -> bool {
        self.preserve_styles
    }
    fn languages(&self) -> (&str, &str) {
        (&self.languages.0, &self.languages.1)
    }
}

pub(super) fn replay(kind: Surface, page: Page, bytes: &[u8]) -> Option<Output> {
    if bytes.len() > MAX_DYNAMIC || (bytes.is_ascii() && !bytes.iter().any(u8::is_ascii_digit)) {
        return None;
    }
    let routes = WARM.try_read().ok()?;
    let warm = routes.get(&kind.route())?;
    if warm.epoch != kind.epoch() {
        return None;
    }
    let doc = kind.document(bytes, page).ok()?;
    if !doc.spans().any(|(kind, _)| kind == Kind::Number) {
        return None;
    }
    let value = pipeline::render(&doc, &mut &*warm, kind.route(), false);
    (matches!(value, Output::Final(_)) && warm.epoch == kind.epoch()).then_some(value)
}

pub(crate) struct Capture<'a, E> {
    engine: &'a mut E,
    queries: Vec<(String, Option<String>)>,
}

impl<E: Engine> Engine for Capture<'_, E> {
    fn languages(&self) -> (&str, &str) {
        self.engine.languages()
    }
    fn field(&self) -> Option<crate::contract::Field> {
        self.engine.field()
    }
    fn set_field(&mut self, field: Option<crate::contract::Field>) {
        self.engine.set_field(field);
    }
    fn surface(&mut self, source: u16) {
        self.engine.surface(source)
    }
    fn preserve_styles(&self) -> bool {
        self.engine.preserve_styles()
    }
    fn query(&mut self, key: &str, live: bool) -> Answer<'_> {
        let answer = self.engine.query(key, live);
        if self.queries.len() < QUERIES && key.len() <= 2048 {
            let value = match &answer {
                Answer::Final(text) if key.len() + text.len() <= 2048 => Some((*text).to_owned()),
                Answer::Failed if key.starts_with(crate::alignment::ALIGNED) => None,
                _ => return answer,
            };
            self.queries.push((key.to_owned(), value));
        }
        answer
    }
    fn boundary(&mut self, source: u16, doc: &Document) -> Option<usize> {
        self.engine.boundary(source, doc)
    }
    fn observer(&mut self) -> Option<&mut crate::structure::Observer> {
        self.engine.observer()
    }
    fn alignment(&self) -> pipeline::Alignment {
        self.engine.alignment()
    }
}

impl<'a, E: Engine> Capture<'a, E> {
    pub fn new(engine: &'a mut E) -> Self {
        Self {
            engine,
            queries: Vec::new(),
        }
    }
    pub fn freeze(self) -> Warm {
        let languages = self.engine.languages();
        Warm {
            align: self.engine.alignment(),
            preserve_styles: self.engine.preserve_styles(),
            languages: (languages.0.into(), languages.1.into()),
            answers: self
                .queries
                .into_iter()
                .map(|(key, value)| (key.into(), value))
                .collect(),
            ..Default::default()
        }
    }

    pub(super) fn commit(self, kind: Surface, epoch: u32) {
        if self.queries.is_empty() {
            return;
        }
        let align = self.engine.alignment();
        let preserve_styles = self.engine.preserve_styles();
        let languages = self.engine.languages();
        if WARM.read().is_ok_and(|routes| {
            routes.get(&kind.route()).is_some_and(|warm| {
                warm.epoch == epoch
                    && warm.preserve_styles == preserve_styles
                    && (&*warm).languages() == languages
                    && warm.align == align
                    && self
                        .queries
                        .iter()
                        .all(|(key, value)| warm.answers.get(key.as_str()) == Some(value))
            })
        }) {
            return;
        }
        let Ok(mut routes) = WARM.write() else { return };
        let warm = routes.entry(kind.route()).or_default();
        if epoch != kind.epoch() {
            return;
        }
        if warm.epoch != epoch
            || warm.align != align
            || warm.preserve_styles != preserve_styles
            || (&*warm).languages() != languages
        {
            *warm = Warm {
                epoch,
                preserve_styles,
                languages: (languages.0.into(), languages.1.into()),
                align,
                ..Default::default()
            };
        }
        for (key, value) in self.queries {
            if let Some(old) = warm.answers.get_mut(key.as_str()) {
                *old = value;
                continue;
            }
            if warm.answers.len() >= QUERIES
                && let Some(old) = warm.order.pop_front()
            {
                warm.answers.remove(&old);
            }
            let key: Arc<str> = key.into();
            warm.order.push_back(key.clone());
            warm.answers.insert(key, value);
        }
    }
}
