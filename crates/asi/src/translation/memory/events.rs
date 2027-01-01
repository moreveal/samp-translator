//! Count independent appearances, not polls of an already visible document.
//! A quiet pipeline is not evidence that a draw disappeared: the renderer
//! can replay a cached result for hours before asking the service again.
use std::collections::HashMap;
use std::time::{Duration, Instant};

type DocumentId = [u8; 32];

// Four 32 Kbit banks take 16 KiB per active surface. A collision can only
// defer admission until a new explicit event or a later session. This filter
// never selects a translation. Evicting old identities instead would count
// the same draws repeatedly when a large set of labels cycles through RAM.
const BANK_WORDS: usize = 512;
const BANKS: usize = 4;
const RENEWAL_TTL: Duration = Duration::from_secs(90);

struct Active {
    seen: Box<[u64]>,
    renewed: HashMap<DocumentId, Instant>,
}

impl Default for Active {
    fn default() -> Self {
        Self {
            seen: vec![0; BANK_WORDS * BANKS].into_boxed_slice(),
            renewed: HashMap::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct Events(HashMap<u16, Active>);

impl Events {
    /// Call when a new source event is observed, even if its answer is
    /// still pending. Multiple notifications coalesce into one opportunity.
    pub(super) fn renew(&mut self, surface: u16, document: DocumentId) {
        let Some(active) = self.0.get_mut(&surface) else {
            // The first observation on this surface already counts.
            return;
        };
        let now = Instant::now();
        let pending = &mut active.renewed;
        if pending.len() >= crate::client::KEEP {
            pending.retain(|_, t| now.saturating_duration_since(*t) < RENEWAL_TTL);
        }
        if pending.len() < crate::client::KEEP || pending.contains_key(&document) {
            pending.insert(document, now);
        }
    }

    /// Only a confirmed owner change (for example a different dialog)
    /// makes every field on the corresponding surface eligible again.
    pub(super) fn reset_surface(&mut self, surface: u16) {
        self.0.remove(&surface);
    }

    /// Call after successful validation. The caller supplies a SHA-256
    /// document identity, so each bank can use independent digest bits.
    pub(super) fn observe(&mut self, surface: u16, document: DocumentId, now: Instant) -> bool {
        if !crate::contract::incoming_surface(surface) {
            return false;
        }
        let active = self.0.entry(surface).or_default();
        let mut fresh = active
            .renewed
            .remove(&document)
            .is_some_and(|t| now.saturating_duration_since(t) < RENEWAL_TTL);
        for (bank, bytes) in document.chunks_exact(8).enumerate() {
            let bit = u16::from_le_bytes([bytes[0], bytes[1]]) as usize;
            let word = &mut active.seen[bank * BANK_WORDS + (bit / 64) % BANK_WORDS];
            let mask = 1u64 << (bit % 64);
            fresh |= *word & mask == 0;
            *word |= mask;
        }
        fresh
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn slow_polls_and_cached_draws_do_not_make_a_second_event() {
        let mut events = Events::default();
        let now = Instant::now();
        let text = Sha256::digest(b"same document").into();
        for surface in [1, 2, 4, 8, 16, 32, 256] {
            assert!(events.observe(surface, text, now));
            for frame in 1..=600 {
                assert!(!events.observe(surface, text, now + Duration::from_millis(frame * 16)));
            }
            assert!(!events.observe(surface, text, now + Duration::from_secs(3600)));
        }
        for surface in [0, 64, 128, 512] {
            assert!(!events.observe(surface, text, now));
        }
    }

    #[test]
    fn one_new_chat_row_or_replaced_dialog_only_renews_its_own_scope() {
        let mut events = Events::default();
        let text = Sha256::digest(b"first").into();
        let other = Sha256::digest(b"second").into();
        for surface in [1, 2] {
            assert!(events.observe(surface, text, Instant::now()));
            assert!(events.observe(surface, other, Instant::now()));
        }
        events.renew(1, text);
        events.renew(1, text);
        let now = Instant::now();
        assert!(!events.observe(1, other, now));
        assert!(!events.observe(2, text, now));
        assert!(events.observe(1, text, now));
        assert!(!events.observe(1, text, now));
        events.reset_surface(2);
        assert!(!events.observe(1, text, now));
        assert!(events.observe(2, text, now));
        assert!(events.observe(2, other, now));
    }

    #[test]
    fn pending_events_are_bounded_and_unconsumed_notices_expire() {
        let mut events = Events::default();
        let first = Sha256::digest(0u32.to_le_bytes()).into();
        assert!(events.observe(1, first, Instant::now()));
        for i in 0u32..10_000 {
            events.renew(1, Sha256::digest(i.to_le_bytes()).into());
        }
        assert!(events.0[&1].renewed.len() <= crate::client::KEEP);
        assert!(!events.observe(1, first, Instant::now() + RENEWAL_TTL));
    }
}
