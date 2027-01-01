//! Route-private examples, separate from model-independent answer keys.
use super::{Batch, Digest, Route, Sha256, VecDeque};
use crate::memory;
type Key = [u8; 32];
pub(super) struct Study {
    route: Key,
    epoch: u64,
    asked: VecDeque<Key>,
    denied: VecDeque<Key>,
    guided: VecDeque<String>,
    samples: VecDeque<(Key, [String; 2])>,
}
fn keep<T>(list: &mut VecDeque<T>, item: T) {
    if list.len() >= 32 {
        list.pop_front();
    }
    list.push_back(item);
}
impl Study {
    pub(super) fn new(route: &Route) -> Self {
        let p = &route.profile;
        let route = Sha256::digest(
            serde_json::to_vec(&("example-v1", &route.pair, p.id, &p.url, &p.model)).unwrap(),
        )
        .into();
        Self {
            route,
            epoch: 0,
            asked: Default::default(),
            denied: Default::default(),
            guided: Default::default(),
            samples: Default::default(),
        }
    }
    fn sync(&mut self) {
        if self.epoch != memory::epoch() {
            self.samples.clear();
            self.denied.clear();
            self.asked.clear();
            self.guided.clear();
            self.epoch = memory::epoch();
        }
    }
    // A shared phrase only selects a candidate. It never authorizes reuse.
    fn key(&self, surface: u16, text: &str) -> Option<Key> {
        if text.len() > 256 || text.contains('/') {
            return None;
        }
        let anchor = if let Some(runs) = text.strip_prefix('\x1e') {
            runs.split('\x1f')
                .filter(|s| s.chars().any(char::is_alphabetic))
                .max_by_key(|s| s.len())?
                .to_owned()
        } else {
            let words: Vec<_> = text.split_whitespace().collect();
            if words.len() < 3 {
                return None;
            }
            words[..2].join(" ")
        };
        if anchor.len() < 4 {
            return None;
        }
        let mut h = Sha256::new();
        h.update(self.route);
        h.update(surface.to_le_bytes());
        h.update(anchor.as_bytes());
        let mut key: Key = h.finalize().into();
        key[0] = (key[0] & 0xf0)
            | if surface == 1 {
                key[0] % 4
            } else {
                4 + key[0] % 12
            };
        Some(key)
    }
    pub(super) fn propose(&mut self, b: &mut Batch) -> Option<Key> {
        if !memory::assisted() || b.items.iter().any(|s| s.contains('/')) {
            return None;
        }
        self.sync();
        let source = b.items.first()?;
        let key = self.key(b.surface, source)?;
        if memory::sample_removed(key) || self.asked.contains(&key) || self.samples.iter().filter(|(k, _)| *k == key).count() >= 3
        {
            return None;
        }
        let example = self
            .samples
            .iter()
            .rev()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .or_else(|| memory::sample(key))?;
        if example[0] == *source
            || self.key(b.surface, &example[0]) != Some(key)
            || example[1].len() > 256
            || !memory::reserve()
        {
            return None;
        }
        keep(&mut self.asked, key);
        if !self.samples.iter().any(|(k, _)| *k == key) {
            keep(&mut self.samples, (key, example.clone()));
        }
        memory::save_sample(key, &example);
        b.example = Some(example);
        Some(key)
    }
    pub(super) fn forget(&mut self, surface: u16, source: &str) {
        self.sync();
        if let Some(key) = self.key(surface, source) {
            self.samples.retain(|(k, _)| *k != key);
            keep(&mut self.asked, key);
            memory::drop_sample(key);
        }
    }
    pub(super) fn learn(
        &mut self,
        surface: u16,
        source: &str,
        target: &str,
        hint: Option<Key>,
        advice: Option<&str>,
    ) -> Option<String> {
        self.sync();
        let key = self.key(surface, source)?;
        if hint == Some(key) {
            keep(&mut self.guided, source.to_owned());
            if matches!(advice, Some("contextual" | "review" | "exact")) {
                keep(&mut self.denied, key);
            }
            if advice == Some("review") {
                self.forget(surface, source);
            }
            // A proposed separator must be a unique, whole internal anchor
            // in both sources. It only changes future alignment requests.
            let anchor = advice?.strip_prefix("independent:")?;
            if !matches!(surface, 4 | 8 | 32 | 256)
                || anchor.len() > 64
                || !anchor.chars().any(char::is_alphabetic)
            {
                return None;
            }
            let old = self
                .samples
                .iter()
                .rev()
                .find(|(k, _)| *k == key)?
                .1
                .first()?;
            let anchor = format!(" {} ", anchor.trim());
            return (source.matches(&anchor).count() == 1 && old.matches(&anchor).count() == 1)
                .then_some(anchor);
        }
        if target.len() > 256 || memory::sample_removed(key) || self.asked.contains(&key) {
            return None;
        }
        let pair = [source.into(), target.into()];
        // Keep one-off originals in RAM only. Persist a bounded example
        // once a second source has actually demonstrated a shared anchor.
        if self
            .samples
            .iter()
            .any(|(k, v)| *k == key && v[0] != source)
        {
            memory::save_sample(key, &pair);
        }
        keep(&mut self.samples, (key, pair));
        None
    }
    pub(super) fn guided(&self, key: &str) -> bool {
        self.epoch == memory::epoch() && self.guided.iter().any(|s| s == key)
    }
    pub(super) fn allowed(&self, surface: u16, key: &str) -> bool {
        self.denied.is_empty()
            || self.epoch != memory::epoch()
            || self
                .key(surface, key)
                .is_none_or(|k| !self.denied.contains(&k))
    }
}
