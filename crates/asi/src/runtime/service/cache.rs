//! Bounded storage for completed model answers.

// A cache hit bypasses the worker's response checks. Bind the stored bytes
// to their exact input so a damaged entry or swapped value becomes a miss.
// This is an in-memory consistency check, with no persisted player text.
#[derive(Default)]
pub(crate) struct Answers {
    items: std::collections::HashMap<String, (String, u64, std::cell::Cell<u64>, usize)>,
    clock: std::cell::Cell<u64>,
    bytes: usize,
}
pub(super) const ANSWER_BYTES: usize = 1024 * 1024;
pub(crate) const ANSWER_COUNT: usize = 1024;

impl Answers {
    fn stamp(key: &str, value: &str) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (key, value).hash(&mut h);
        h.finish()
    }

    fn charge(key: &String, value: &String) -> usize {
        key.capacity()
            + value.capacity()
            + size_of::<(String, (String, u64, std::cell::Cell<u64>, usize))>()
            + 24
    }
    pub(super) fn remove(&mut self, key: &str) {
        if let Some((_, (_, _, _, charge))) = self.items.remove_entry(key) {
            self.bytes -= charge;
        }
    }
    pub(super) fn clear(&mut self) {
        self.items.clear();
        self.bytes = 0;
    }
    pub(super) fn insert(&mut self, key: String, value: String) -> Vec<String> {
        self.remove(&key);
        let charge = Self::charge(&key, &value);
        let mut removed = Vec::new();
        if charge > ANSWER_BYTES {
            return removed;
        }
        while self.items.len() >= ANSWER_COUNT || self.bytes + charge > ANSWER_BYTES {
            let Some(old) = self
                .items
                .iter()
                .min_by_key(|(_, (_, _, used, _))| used.get())
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.remove(&old);
            removed.push(old);
        }
        let stamp = Self::stamp(&key, &value);
        let used = self.clock.get().wrapping_add(1);
        self.clock.set(used);
        self.bytes += charge;
        self.items
            .insert(key, (value, stamp, std::cell::Cell::new(used), charge));
        removed
    }
    pub(crate) fn get(&self, key: &str) -> Option<&String> {
        let (value, stamp, used, _) = self.items.get(key)?;
        if Self::stamp(key, value) != *stamp {
            return None;
        }
        let now = self.clock.get().wrapping_add(1);
        self.clock.set(now);
        used.set(now);
        Some(value)
    }

    pub(super) fn contains_slot(&self, key: &str) -> bool {
        self.items.contains_key(key)
    }

    #[cfg(test)]
    pub(super) fn charged_bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn keys(&self) -> impl Iterator<Item = &String> {
        self.items.keys()
    }

    #[cfg(test)]
    pub(crate) fn payload(&self) -> usize {
        self.items
            .iter()
            .map(|(key, (value, _, _, _))| key.len() + value.len() + size_of::<u64>())
            .sum()
    }

    #[cfg(test)]
    pub(crate) fn damage(&mut self, key: &str) {
        self.items.get_mut(key).unwrap().0.push('!');
    }
}

#[cfg(test)]
impl std::ops::Index<&str> for Answers {
    type Output = String;
    fn index(&self, key: &str) -> &String {
        self.get(key).unwrap()
    }
}
