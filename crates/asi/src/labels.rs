//! Live subscriptions for one local label pool. Content is shared only inside
//! the current decoder/model epoch. No client addresses leave the draw call.
use super::Ready;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

pub const COUNT: usize = 2048;
#[derive(Default)]
struct Slot {
    generation: u64,
    revision: u64,
    raw: Option<Arc<[u8]>>,
}
struct Entry {
    users: usize,
    ready: Option<Ready>,
}
#[derive(Default)]
pub(super) struct Labels {
    slots: Vec<Slot>,
    entries: HashMap<Arc<[u8]>, Entry>,
    waiting: VecDeque<Arc<[u8]>>,
    cursor: usize,
    turns: u8,
}

impl Labels {
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn advance(&mut self, step: usize) {
        self.cursor = (self.cursor + step) % COUNT;
    }
    pub fn ticket(&self, raw: &[u8]) -> Option<Arc<[u8]>> {
        self.entries.get_key_value(raw).map(|(key, _)| key.clone())
    }
    // Return the previous subscription only when the last user has left.
    pub fn update(&mut self, id: usize, raw: Option<&[u8]>) -> Option<Arc<[u8]>> {
        let mut removed = None;
        if self.slots.is_empty() {
            self.slots.resize_with(COUNT, Slot::default);
        }
        let slot = &mut self.slots[id];
        if slot.raw.as_deref() == raw {
            return None;
        }
        if let Some(old) = slot.raw.take() {
            let item = self.entries.get_mut(&old).unwrap();
            item.users -= 1;
            if item.users == 0 {
                if item.ready.is_none() {
                    self.waiting.retain(|v| !Arc::ptr_eq(v, &old));
                }
                self.entries.remove(&old);
                removed = Some(old);
            }
        } else {
            slot.generation = slot.generation.wrapping_add(1);
            slot.revision = 0;
        }
        slot.revision = slot.revision.wrapping_add(1);
        let Some(raw) = raw else { return removed };
        let key = if let Some((key, _)) = self.entries.get_key_value(raw) {
            key.clone()
        } else {
            let key: Arc<[u8]> = raw.into();
            self.waiting.push_back(key.clone());
            self.entries.insert(
                key.clone(),
                Entry {
                    users: 0,
                    ready: None,
                },
            );
            key
        };
        self.entries.get_mut(&key).unwrap().users += 1;
        slot.raw = Some(key);
        removed
    }
    pub fn get(&self, raw: &[u8]) -> Option<&Ready> {
        self.entries.get(raw)?.ready.as_ref()
    }
    pub fn next(&mut self, reserved: bool) -> Option<Arc<[u8]>> {
        if reserved {
            self.turns = self.turns.wrapping_add(1);
            if !self.turns.is_multiple_of(8) {
                return None;
            }
        }
        self.waiting.front().cloned()
    }
    pub fn complete(
        &mut self,
        raw: &[u8],
        ticket: Option<&Arc<[u8]>>,
        value: Ready,
    ) -> Result<(), Ready> {
        if let Some((key, _)) = self.entries.get_key_value(raw)
            && ticket.is_none_or(|old| Arc::ptr_eq(old, key))
        {
            if self.waiting.front().is_some_and(|v| Arc::ptr_eq(v, key)) {
                self.waiting.pop_front();
            } else {
                self.waiting.retain(|v| !Arc::ptr_eq(v, key));
            }
            self.entries.get_mut(raw).unwrap().ready = Some(value);
            Ok(())
        } else {
            Err(value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn background_share_reuse_and_cancellation() {
        let mut pool = Labels::default();
        for id in 0..COUNT {
            pool.update(id, Some(&id.to_le_bytes()));
        }
        let old = pool.next(false).unwrap();
        pool.update(0, None);
        pool.update(0, Some(&old));
        assert!(
            pool.complete(&old, Some(&old), Ready::Text("late".into()))
                .is_err()
        );
        assert_eq!(pool.slots[0].generation, 2);
        let shared = pool.next(false).unwrap();
        pool.update(2, Some(&shared));
        pool.update(1, None);
        assert!(
            pool.complete(&shared, Some(&shared), Ready::Text("shared".into()))
                .is_ok()
        );
        assert!(pool.get(&shared).is_some());
        for _ in 0..8 * COUNT {
            if let Some(key) = pool.next(true) {
                assert!(
                    pool.complete(&key, Some(&key), Ready::Text("ready".into()))
                        .is_ok()
                );
            }
        }
        assert!(pool.next(false).is_none());
        assert_eq!(pool.entries.len(), COUNT - 1);
        assert!(pool.entries.values().all(|e| e.ready.is_some()));
    }
}
