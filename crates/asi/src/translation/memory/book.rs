//! One partition of accepted translation memory.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub(super) type Key = [u8; 32];
const LEGACY: &[u8; 8] = b"STMEM\0\x01\0";
const TEXT_ONLY: &[u8; 8] = b"STMEM\0\x02\0";
const MAGIC: &[u8; 8] = b"STMEM\0\x03\0";
const BUDGET: usize = 2 * 1024 * 1024;
const MAX_ANSWER: usize = 32768;
// Charge for the map, both secondary indexes, node slack and allocator overhead.
const OVERHEAD: usize = 416;
const DAY: u64 = 86400;
const DEBOUNCE: u64 = 10;
struct Entry {
    seen: u64,
    confirmations: u8,
    text: Box<str>,
    source: Box<str>,
}
impl Entry {
    fn charge(&self) -> usize {
        OVERHEAD + self.text.len() + self.source.len()
    }
    fn expiry(&self) -> u64 {
        self.seen.saturating_add(if self.confirmations >= 2 {
            30 * DAY
        } else {
            7 * DAY
        })
    }
    // A fresh agreement buys six hours of retention under pressure. Cap the bonus so
    // old traffic never crowds out a new working set indefinitely.
    fn priority(&self) -> u64 {
        self.seen
            .saturating_add(u64::from(self.confirmations.min(28)) * (DAY / 4))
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
    answers: Order,
    expires: Order,
    bytes: usize,
}

impl Book {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.answers.len()
    }
    pub(super) fn entries(&self) -> impl Iterator<Item = (Key, &str, &str)> + '_ {
        self.answers.iter().rev().map(|(_, key)| {
            (
                *key,
                self.items[key].source.as_ref(),
                self.items[key].text.as_ref(),
            )
        })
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
            let text = self.items[key].text.as_ref();
            if text.len() + 128 <= limit {
                limit -= text.len() + 128;
                result.push((*key, text.to_owned()));
            }
        }
        result
    }
    fn insert(&mut self, key: Key, entry: Entry) {
        self.bytes += entry.charge();
        self.expires.insert((entry.expiry(), key));
        self.answers.insert((entry.priority(), key));
        self.items.insert(key, entry);
    }
    pub(super) fn remove(&mut self, key: &Key) {
        if let Some(entry) = self.items.remove(key) {
            self.bytes -= entry.charge();
            self.expires.remove(&(entry.expiry(), *key));
            self.answers.remove(&(entry.priority(), *key));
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
        Some(&self.items.get(key)?.text)
    }
    // Fill an old hash-only entry on an exact hit without renewing its
    // lifetime, raising confidence or displacing another translation.
    pub(super) fn attach(&mut self, key: Key, source: &str) {
        if !valid(source) || self.bytes + source.len() > BUDGET {
            return;
        }
        if let Some(item) = self.items.get_mut(&key)
            && item.source.is_empty()
        {
            item.source = source.into();
            self.bytes += source.len();
        }
    }
    #[cfg(test)]
    pub(super) fn record(&mut self, key: Key, value: &str, now: u64) -> bool {
        self.record_pair(key, "", value, now)
    }
    pub(super) fn record_pair(&mut self, key: Key, source: &str, value: &str, now: u64) -> bool {
        let source = if valid(source) { source } else { "" };
        if !valid(value) {
            return false;
        }
        self.expire(now);
        let mut confirmations = 1;
        if let Some(old) = self.items.get(&key) {
            if old.text.as_ref() == value && now.saturating_sub(old.seen) < DEBOUNCE {
                self.attach(key, source);
                return false;
            }
            if old.text.as_ref() == value {
                confirmations = old.confirmations.saturating_add(1);
            }
            self.remove(&key);
        }
        let entry = Entry {
            seen: now,
            confirmations,
            text: value.into(),
            source: source.into(),
        };
        while self.bytes + entry.charge() > BUDGET {
            let Some(&(_, victim)) = self.answers.first() else {
                return false;
            };
            self.remove(&victim);
        }
        self.insert(key, entry);
        true
    }

    pub(super) fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        for (key, entry) in &self.items {
            out.extend_from_slice(key);
            out.extend_from_slice(&entry.seen.to_le_bytes());
            out.push(entry.confirmations);
            out.extend_from_slice(&(entry.text.len() as u16).to_le_bytes());
            out.extend_from_slice(entry.text.as_bytes());
            out.extend_from_slice(&(entry.source.len() as u16).to_le_bytes());
            out.extend_from_slice(entry.source.as_bytes());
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
        let legacy = body.starts_with(LEGACY);
        let pairs = body.starts_with(MAGIC);
        let mut input = body.strip_prefix(if legacy {
            LEGACY
        } else if pairs {
            MAGIC
        } else {
            TEXT_ONLY
        })?;
        let mut previous = None;
        while !input.is_empty() {
            let (header, tail) = input.split_at_checked(43)?;
            let key: Key = header[..32].try_into().ok()?;
            if previous.is_some_and(|p| p >= key) {
                return None;
            }
            previous = Some(key);
            let seen = u64::from_le_bytes(header[32..40].try_into().ok()?);
            // The old counter included cache reads, so it cannot establish confidence.
            let confirmations = if legacy { 1 } else { header[40] };
            let length = usize::from(u16::from_le_bytes(header[41..43].try_into().ok()?));
            let (raw, rest) = tail.split_at_checked(if length == 0 { 8 } else { length })?;
            input = rest;
            // Older versions kept eight-byte probation markers without text.
            if length == 0 {
                if pairs {
                    return None;
                }
                continue;
            }
            let text = std::str::from_utf8(raw).ok()?;
            if confirmations == 0 || !valid(text) {
                return None;
            }
            let source = if pairs {
                let (size, tail) = input.split_at_checked(2)?;
                let (raw, rest) =
                    tail.split_at_checked(u16::from_le_bytes(size.try_into().ok()?) as usize)?;
                input = rest;
                let source = std::str::from_utf8(raw).ok()?;
                if !source.is_empty() && !valid(source) {
                    return None;
                }
                source
            } else {
                ""
            };
            let entry = Entry {
                source: source.into(),
                seen,
                confirmations,
                text: text.into(),
            };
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
    fn first_final_survives_reload_and_correction_bypasses_debounce() {
        let mut b = Book::default();
        assert!(b.record(key(1), "old", 0));
        let mut b = Book::restore(&b.encode(), 1).unwrap();
        assert_eq!(b.get(&key(1), 1), Some("old"));
        assert!(!b.record(key(1), "old", 1));
        assert!(b.record(key(1), "fresh", 1));
        assert_eq!(b.get(&key(1), 7 * DAY), Some("fresh"));
        assert_eq!(b.get(&key(1), 7 * DAY + 1), None);
    }
    #[test]
    fn agreement_extends_lifetime_but_a_new_answer_starts_weak() {
        let mut b = Book::default();
        assert!(b.record(key(1), "first", 0));
        assert!(b.record(key(1), "first", 20));
        let mut b = Book::restore(&b.encode(), 8 * DAY).unwrap();
        assert_eq!(b.get(&key(1), 8 * DAY), Some("first"));
        assert!(b.record(key(1), "correction", 8 * DAY));
        assert_eq!(b.get(&key(1), 15 * DAY), None);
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
        assert!(b.get(&key(0), 4500).is_some());
        assert_eq!(b.len(), Book::restore(&b.encode(), 4500).unwrap().len());
    }
    #[test]
    fn old_answers_gain_an_original_without_extending_expiry() {
        for magic in [LEGACY, TEXT_ONLY] {
            let mut raw = magic.to_vec();
            raw.extend_from_slice(&key(1));
            raw.extend_from_slice(&5u64.to_le_bytes());
            raw.push(1);
            raw.extend_from_slice(&4u16.to_le_bytes());
            raw.extend_from_slice(b"Door");
            raw.extend_from_slice(&Sha256::digest(&raw));
            let mut old = Book::restore(&raw, 10).unwrap();
            assert_eq!(old.entries().next(), Some((key(1), "", "Door")));
            old.attach(key(1), "Puerta");
            let mut current = Book::restore(&old.encode(), 20).unwrap();
            assert_eq!(current.entries().next(), Some((key(1), "Puerta", "Door")));
            assert_eq!(current.get(&key(1), 5 + 7 * DAY), None);
        }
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
