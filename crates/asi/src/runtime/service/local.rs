//! Short parallel waves. Observe progress only after dispatch.
use super::*;
use std::collections::VecDeque;
use std::sync::atomic::AtomicUsize;

// Keep a logical processor for the client and avoid scheduling both siblings
// of every core. Single-lane execution also works under a one-CPU affinity.
static EXTRA: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
pub(super) struct Local {
    waiting: VecDeque<String>,
    active: Vec<Option<String>>,
    permits: usize,
    sequence: u64,
}

impl Drop for Local {
    fn drop(&mut self) {
        EXTRA.fetch_sub(self.permits, Ordering::Relaxed);
    }
}

impl Local {
    pub fn reset(&mut self) {
        self.waiting.clear();
    }
    pub fn grouped(&self) -> bool {
        !self.active.is_empty()
    }
    pub fn waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
    pub fn enqueue(&mut self, key: &str, fresh: bool) -> bool {
        if fresh && let Some(index) = self.waiting.iter().position(|k| k == key) {
            if let Some(key) = self.waiting.remove(index) {
                self.waiting.push_front(key);
            }
            return false;
        }
        if self.active.iter().flatten().any(|k| k == key)
            || self.waiting.iter().any(|k| k == key)
            || self.waiting.len() >= ANSWER_COUNT
        {
            return false;
        }
        if fresh {
            self.waiting.push_front(key.into());
        } else {
            self.waiting.push_back(key.into());
        }
        true
    }

    pub fn take(&mut self, sequence: u64, index: usize) -> Option<String> {
        if self.sequence != sequence {
            return None;
        }
        let key = self.active.get_mut(index)?.take()?;
        if self.active.iter().all(Option::is_none) {
            self.active.clear();
            EXTRA.fetch_sub(std::mem::take(&mut self.permits), Ordering::Relaxed);
        }
        Some(key)
    }
}

impl Service {
    pub(super) fn start_wave(&mut self) {
        let Some(cpu) = self.cpu.as_mut() else { return };
        if self.pending.is_some() || !cpu.waiting() || !self.ready || self.local_unavailable {
            return;
        }
        let capacity = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .div_ceil(2)
            .saturating_sub(1);
        // One CPU share covers a native chat-sized input. Larger inputs
        // and three-beam decoding use more of the same workspace budget.
        let mut budget = capacity + 1;
        let width = cpu
            .waiting
            .iter()
            .take_while(|key| {
                let cost = key.len().max(1).div_ceil(128) * if self.beam_search { 3 } else { 1 };
                if cost > budget {
                    return false;
                }
                budget -= cost;
                true
            })
            .count()
            .max(1);
        let extra = width - 1;
        let previous = EXTRA
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                Some(used + extra.min(capacity.saturating_sub(used)))
            })
            .unwrap();
        let permits = extra.min(capacity.saturating_sub(previous));
        let keys: Vec<_> = cpu.waiting.iter().take(permits + 1).collect();
        cpu.sequence = cpu.sequence.wrapping_add(1);
        let frame = if permits == 0 {
            keys[0].clone()
        } else {
            format!(
                "\x1d{}",
                serde_json::to_string(&(cpu.sequence, keys)).unwrap()
            )
        };
        if self.tx.try_send((frame, false, false)).is_err() {
            EXTRA.fetch_sub(permits, Ordering::Relaxed);
            return;
        }
        self.started = Instant::now();
        self.watch.begin(self.started);
        self.pending = cpu.waiting.front().cloned();
        if permits == 0 {
            cpu.waiting.pop_front();
        } else {
            cpu.permits = permits;
            cpu.active = cpu.waiting.drain(..=permits).map(Some).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_promotes_pending_keys_and_rejects_duplicate_or_stale_cpu_answers() {
        let mut local = Local::default();
        for key in ["old", "new", "tail"] {
            assert!(local.enqueue(key, false));
        }
        assert!(!local.enqueue("new", true));
        assert_eq!(local.waiting.front().unwrap(), "new");
        local.active = local.waiting.drain(..).map(Some).collect();
        local.sequence = 4;
        assert!(local.take(3, 0).is_none());
        assert_eq!(local.take(4, 2).as_deref(), Some("tail"));
        assert!(local.take(4, 2).is_none());
        assert_eq!(local.take(4, 0).as_deref(), Some("new"));
        assert_eq!(local.take(4, 1).as_deref(), Some("old"));
        assert!(!local.grouped());
    }
}
