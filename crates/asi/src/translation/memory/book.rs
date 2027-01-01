//! One partition of translation memory. Candidate records never contain an answer.
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    hash::{BuildHasher, RandomState},
    sync::LazyLock,
};

pub(super) type Key = [u8; 32];
const MAGIC: &[u8; 8] = b"STMEM\0\x01\0";
const BUDGET: usize = 2 * 1024 * 1024;
const MAX_CANDIDATES: usize = 1024;
const MAX_ANSWER: usize = 32768;
// Charge for the map, both secondary indexes, node slack and allocator overhead.
const OVERHEAD: usize = 416;
const DAY: u64 = 86400;
const DEBOUNCE: u64 = 10;
pub(super) const DEBOUNCE_TIME: std::time::Duration = std::time::Duration::from_secs(DEBOUNCE);
// All partitions and reloads in one process share this opaque session marker.
static SESSION: LazyLock<u64> = LazyLock::new(|| RandomState::new().hash_one(()));

struct Entry {
    seen: u64,
    hits: u8,
    data: Data,
}
enum Data {
    Candidate(u64),
    Answer(Box<str>),
}
impl Entry {
    fn value(&self) -> Option<&str> {
        match &self.data {
            Data::Answer(v) => Some(v),
            Data::Candidate(_) => None,
        }
    }
    fn charge(&self) -> usize {
        OVERHEAD + self.value().map_or(0, str::len)
    }
    fn expiry(&self) -> u64 {
        self.seen.saturating_add(if self.value().is_some() {
            60 * DAY
        } else {
            7 * DAY
        })
    }
    // A hit buys six hours of retention under pressure. Cap the bonus so
    // old traffic never crowds out a new working set indefinitely.
    fn priority(&self) -> u64 {
        self.seen
            .saturating_add(u64::from(self.hits.min(28)) * (DAY / 4))
    }
}
fn valid(text: &str) -> bool {
    text.len() <= MAX_ANSWER
        && !text.trim().is_empty()
        && !text.chars().any(|c| c.is_control() && c != '\x1f')
}

type Order = BTreeSet<(u64, Key)>;
#[derive(Default)]
pub(super) struct Book {
    items: BTreeMap<Key, Entry>,
    candidates: Order,
    answers: Order,
    expires: Order,
    bytes: usize,
}

impl Book {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.answers.len()
    }
    pub(super) fn index(&self) -> impl Iterator<Item = Key> + '_ {
        self.answers.iter().map(|(_, key)| *key)
    }
    pub(super) fn hot(&self, mut limit: usize) -> Vec<(Key, String)> {
        let mut result = Vec::new();
        for (_, key) in self.answers.iter().rev() {
            if limit <= 128 {
                break;
            }
            if let Some(text) = self.items[key].value()
                && text.len() + 128 <= limit
            {
                limit -= text.len() + 128;
                result.push((*key, text.to_owned()));
            }
        }
        result
    }
    fn rank(&mut self, entry: &Entry) -> &mut Order {
        if entry.value().is_some() {
            &mut self.answers
        } else {
            &mut self.candidates
        }
    }
    fn insert(&mut self, key: Key, entry: Entry) {
        self.bytes += entry.charge();
        self.expires.insert((entry.expiry(), key));
        self.rank(&entry).insert((entry.priority(), key));
        self.items.insert(key, entry);
    }
    pub(super) fn remove(&mut self, key: &Key) {
        if let Some(entry) = self.items.remove(key) {
            self.bytes -= entry.charge();
            self.expires.remove(&(entry.expiry(), *key));
            self.rank(&entry).remove(&(entry.priority(), *key));
        }
    }
    fn expire(&mut self, now: u64) {
        while let Some(&(time, key)) = self.expires.first() {
            if time > now {
                break;
            }
            self.remove(&key);
        }
    }
    pub(super) fn get(&mut self, key: &Key, now: u64) -> Option<&str> {
        self.expire(now);
        self.items.get(key)?.value()
    }
    pub(super) fn record(&mut self, key: Key, value: &str, now: u64) -> bool {
        self.observe(key, value, now, *SESSION)
    }
    fn observe(&mut self, key: Key, value: &str, now: u64, session: u64) -> bool {
        if !valid(value) {
            return false;
        }
        self.expire(now);
        let mut hits = 1;
        let mut keep = false;
        if let Some(old) = self.items.get(&key) {
            let previous_session = matches!(old.data, Data::Candidate(id) if id != session);
            if !previous_session && now.saturating_sub(old.seen) < DEBOUNCE {
                return false;
            }
            hits = old.hits.saturating_add(1);
            keep = previous_session || old.value().is_some() || hits >= 3;
            self.remove(&key);
        }
        let data = if keep {
            Data::Answer(value.into())
        } else {
            Data::Candidate(session)
        };
        let entry = Entry {
            seen: now,
            hits,
            data,
        };
        // Give a full partition room to learn new keys without letting
        // one-off chat evict the entire pool of reusable answers.
        while self.bytes + entry.charge() > BUDGET
            || (!keep && self.candidates.len() >= MAX_CANDIDATES)
        {
            let victims = if self.candidates.len() > 64 {
                &self.candidates
            } else {
                &self.answers
            };
            let Some(&(_, victim)) = victims.first() else {
                return false;
            };
            self.remove(&victim);
        }
        self.insert(key, entry);
        true
    }

    // Little-endian, sorted by key. Length zero selects the fixed eight-byte
    // session marker. The footer binds every key, timestamp and answer together.
    pub(super) fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for (key, entry) in &self.items {
            out.extend_from_slice(key);
            out.extend_from_slice(&entry.seen.to_le_bytes());
            out.push(entry.hits);
            let len = entry.value().map_or(0, str::len) as u16;
            out.extend_from_slice(&len.to_le_bytes());
            match &entry.data {
                Data::Candidate(id) => out.extend_from_slice(&id.to_le_bytes()),
                Data::Answer(text) => out.extend_from_slice(text.as_bytes()),
            }
        }
        let checksum = Sha256::digest(&out);
        out.extend_from_slice(&checksum);
        out
    }

    pub(super) fn restore(plain: &[u8], now: u64) -> Option<Self> {
        let mut book = Self::default();
        if plain.is_empty() {
            return Some(book);
        }
        if plain.len() > BUDGET {
            return None;
        }
        let (body, checksum) = plain.split_at(plain.len().checked_sub(32)?);
        if &Sha256::digest(body)[..] != checksum {
            return None;
        }
        let mut input = body.strip_prefix(MAGIC)?;
        let mut previous = None;
        while !input.is_empty() {
            let (header, tail) = input.split_at_checked(43)?;
            let key: Key = header[..32].try_into().ok()?;
            if previous.is_some_and(|p| p >= key) {
                return None;
            }
            previous = Some(key);
            let seen = u64::from_le_bytes(header[32..40].try_into().ok()?);
            let hits = header[40];
            let length = usize::from(u16::from_le_bytes(header[41..43].try_into().ok()?));
            let (raw, rest) = tail.split_at_checked(if length == 0 { 8 } else { length })?;
            input = rest;
            let data = if length == 0 {
                if !(1..=2).contains(&hits) || book.candidates.len() >= MAX_CANDIDATES {
                    return None;
                }
                Data::Candidate(u64::from_le_bytes(raw.try_into().ok()?))
            } else {
                let text = std::str::from_utf8(raw).ok()?;
                if hits < 2 || !valid(text) {
                    return None;
                }
                Data::Answer(text.into())
            };
            let entry = Entry { seen, hits, data };
            if seen > now || book.bytes + entry.charge() > BUDGET {
                return None;
            }
            book.insert(key, entry);
        }
        book.expire(now);
        Some(book)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(i: u64) -> Key {
        let mut key = [0; 32];
        key[..8].copy_from_slice(&i.to_be_bytes());
        key
    }
    fn promote(book: &mut Book, i: u64, text: &str, now: u64) {
        for t in [now, now + 10, now + 20] {
            assert!(book.record(key(i), text, t));
        }
    }
    #[test]
    fn redraws_and_partition_reloads_do_not_promote_candidates() {
        let mut b = Book::restore(&[], 0).unwrap();
        let k = key(1);
        assert!(b.record(k, "unused", 10));
        assert!(!b.record(k, "unused", 19));
        assert!(b.record(k, "unused", 20));
        let payload = b.encode();
        assert!(!payload.windows(6).any(|s| s == b"unused"));
        let mut reloaded = Book::restore(&payload, 20).unwrap();
        assert!(!reloaded.record(k, "unused", 20));
        assert_eq!(reloaded.len(), 0);
        assert_eq!(reloaded.get(&k, 20), None);
        assert!(reloaded.record(k, "цвет\x1fтекст", 30));
        assert_eq!(reloaded.index().collect::<Vec<_>>(), [k]);
        let mut restored = Book::restore(&reloaded.encode(), 30).unwrap();
        assert_eq!(restored.get(&k, 30), Some("цвет\x1fтекст"));
        restored.remove(&k);
        assert_eq!((restored.len(), restored.bytes), (0, 0));
    }
    #[test]
    fn distinct_process_and_expiry() {
        let mut b = Book::default();
        for i in [1, 2] {
            assert!(b.observe(key(i), "old", 0, 10));
        }
        let mut b = Book::restore(&b.encode(), 1).unwrap();
        assert!(b.observe(key(1), "fresh", 1, 11));
        assert_eq!(b.get(&key(1), 1), Some("fresh"));
        let mut b = Book::restore(&b.encode(), 7 * DAY).unwrap();
        assert!(b.observe(key(2), "later", 7 * DAY, 11));
        assert_eq!(b.get(&key(2), 7 * DAY), None);
        assert_eq!(b.get(&key(1), 60 * DAY), Some("fresh"));
        assert_eq!(b.get(&key(1), 60 * DAY + 1), None);
    }
    #[test]
    fn pressure_retains_frequent_and_recent_answers() {
        let mut b = Book::default();
        let text = "a".repeat(MAX_ANSWER);
        assert!(!b.record(key(0), &(text.clone() + "!"), 0));
        promote(&mut b, 0, &text, 0);
        assert!(b.record(key(0), &text, 30));
        for i in 1..100 {
            promote(&mut b, i, &text, 30 * i);
        }
        assert!(b.bytes <= BUDGET);
        assert_eq!(b.get(&key(1), 3000), None);
        assert_eq!(b.hot(MAX_ANSWER + 127).len(), 0);
        let hot = b.hot(2 * (MAX_ANSWER + 128));
        assert_eq!((hot[0].0, hot[1].0), (key(0), key(99)));
        for i in 100..1500 {
            b.record(key(i), "rare", 3000 + i);
        }
        assert!(b.bytes <= BUDGET);
        assert!(b.candidates.len() <= MAX_CANDIDATES);
        assert!(b.get(&key(0), 4500).is_some());
        assert_eq!(b.len(), Book::restore(&b.encode(), 4500).unwrap().len());
    }
    #[test]
    fn damaged_truncated_or_duplicate_records_are_rejected() {
        let mut b = Book::default();
        promote(&mut b, 1, "answer", 0);
        let good = b.encode();
        for i in 1..good.len() {
            assert!(Book::restore(&good[..i], 40).is_none());
        }
        for index in [0, MAGIC.len(), good.len() - 33, good.len() - 1] {
            let mut bad = good.clone();
            bad[index] ^= 1;
            assert!(Book::restore(&bad, 40).is_none());
        }
        let mut duplicate = good[..good.len() - 32].to_vec();
        duplicate.extend_from_within(MAGIC.len()..);
        let checksum = Sha256::digest(&duplicate);
        duplicate.extend_from_slice(&checksum);
        assert!(Book::restore(&duplicate, 40).is_none());
    }
}
