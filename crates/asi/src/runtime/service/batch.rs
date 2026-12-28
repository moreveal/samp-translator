//! Bounded LLM work per connection. Only the session thread touches the queue.
use super::*;
use crate::contract::{BATCH_SIZE, Batch, BatchResult, PARALLEL, Route};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, Weak};

const WINDOW: Duration = Duration::from_millis(12);

#[derive(Default)]
struct Limit {
    active: usize,
    resume: Option<Instant>,
}

// Share a budget across directions and surfaces without retaining credentials.
fn limit(route: &Route) -> Arc<Mutex<Limit>> {
    type Limits = HashMap<[u8; 32], Weak<Mutex<Limit>>>;
    static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(Default::default);
    let p = &route.profile;
    let mut digest = Sha256::new();
    digest.update(p.url.trim_end_matches('/'));
    digest.update([0]);
    digest.update(&p.key);
    let key = digest.finalize().into();
    let mut limits = LIMITS.lock().unwrap();
    limits.retain(|_, v| v.strong_count() > 0);
    if let Some(existing) = limits.get(&key).and_then(Weak::upgrade) {
        return existing;
    }
    let value = Arc::new(Mutex::new(Limit::default()));
    limits.insert(key, Arc::downgrade(&value));
    value
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attempt {
    Incoming,
    Retry,
    Draft,
}

struct Sent {
    keys: Vec<String>,
    attempt: Attempt,
    started: Instant,
    obsolete: bool,
}

pub(super) struct Queue {
    waiting: VecDeque<(String, Instant)>,
    retries: VecDeque<Vec<String>>,
    sent: HashMap<u64, Sent>,
    limit: Arc<Mutex<Limit>>,
    next: u64,
    tokens: usize,
    paused: Option<Instant>,
}

impl Drop for Queue {
    fn drop(&mut self) {
        self.limit.lock().unwrap().active -= self.sent.len();
    }
}

impl Queue {
    pub fn new(route: &Route) -> Option<Self> {
        if route.probe
            || route.cpu
            || route.fallback.is_some()
            || !(2..=10).contains(&route.profile.id)
        {
            return None;
        }
        Some(Self {
            waiting: Default::default(),
            retries: Default::default(),
            sent: Default::default(),
            limit: limit(route),
            next: 0,
            tokens: route.profile.tokens as usize,
            paused: None,
        })
    }

    pub fn reset(&mut self) {
        self.waiting.clear();
        self.retries.clear();
        for job in self.sent.values_mut() {
            job.obsolete = true;
        }
    }

    pub fn busy(&self) -> bool {
        !self.sent.is_empty() || !self.waiting.is_empty() || !self.retries.is_empty()
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.waiting.iter().any(|(s, _)| s == key)
            || self.retries.iter().flatten().any(|s| s == key)
            || self
                .sent
                .values()
                .any(|s| !s.obsolete && s.keys.iter().any(|k| k == key))
    }

    // Cap the whole completion at the player's limit, including the JSON envelope.
    fn group(&self) -> usize {
        let mut budget = self.tokens;
        let mut count = 0;
        for (text, _) in self.waiting.iter().take(BATCH_SIZE) {
            let estimate = 16 + text.chars().count().div_ceil(2);
            if estimate > budget {
                break;
            }
            budget -= estimate;
            count += 1;
        }
        count.max(1)
    }

    fn send(
        &mut self,
        keys: Vec<String>,
        tx: &SyncSender<(String, bool, bool)>,
        attempt: Attempt,
    ) -> bool {
        let mut limit = self.limit.lock().unwrap();
        // Keep one slot free for a draft even when chat history is full.
        if limit.active >= PARALLEL - usize::from(attempt != Attempt::Draft) {
            return false;
        }
        self.next = self.next.wrapping_add(1);
        let batch = Batch {
            id: self.next,
            items: keys,
        };
        let Ok(line) = serde_json::to_string(&batch) else {
            return false;
        };
        if tx.try_send((line, false, false)).is_err() {
            return false;
        }
        limit.active += 1;
        self.sent.insert(
            batch.id,
            Sent {
                keys: batch.items,
                attempt,
                started: Instant::now(),
                obsolete: false,
            },
        );
        true
    }

    fn flush(&mut self, tx: &SyncSender<(String, bool, bool)>) {
        if self.blocked() {
            return;
        }
        // Keep capacity for fresh chat when a malformed batch needs several
        // independent retries. Reuse the same connection budget as first attempts.
        if let Some(keys) = self.retries.front()
            && (self.waiting.is_empty() || !self.sent.values().any(|s| s.attempt == Attempt::Retry))
            && self.send(keys.clone(), tx, Attempt::Retry)
        {
            self.retries.pop_front();
        }
        while let Some((_, since)) = self.waiting.front() {
            let count = self.group();
            if count < BATCH_SIZE && count == self.waiting.len() && since.elapsed() < WINDOW {
                break;
            }
            let keys = self
                .waiting
                .iter()
                .take(count)
                .map(|(key, _)| key.clone())
                .collect();
            if !self.send(keys, tx, Attempt::Incoming) {
                break;
            }
            self.waiting.drain(..count);
        }
    }

    fn pause(&mut self, status: u32, retry: u32) {
        // A bad translation is specific to its input, not a connection failure.
        if status == 12 {
            return;
        }
        let seconds = match (retry, status) {
            (0, 3..=10) => 60,
            (0, _) => 5,
            (n, _) => n,
        };
        let until = Instant::now() + Duration::from_secs(seconds as u64);
        self.paused = self.paused.max(Some(until));
        if status == 9 {
            let mut limit = self.limit.lock().unwrap();
            limit.resume = limit.resume.max(Some(until));
        }
    }

    fn blocked(&self) -> bool {
        let now = Instant::now();
        self.limit
            .lock()
            .unwrap()
            .resume
            .is_some_and(|until| now < until)
            || self.paused.is_some_and(|until| now < until)
    }
}

impl Service {
    pub(super) fn enqueue_llm(&mut self, key: &str, live: bool) {
        let queue = self.llm.as_mut().unwrap();
        if queue.contains(key) {
            return;
        }
        if live {
            // Never replay an editor revision after the player changes it.
            if queue.blocked() {
                self.fail_llm(key.to_owned());
            } else {
                queue.send(vec![key.to_owned()], &self.tx, Attempt::Draft);
            }
        } else if queue.waiting.len() + queue.retries.iter().map(Vec::len).sum::<usize>()
            < PARALLEL * BATCH_SIZE
        {
            queue.waiting.push_back((key.to_owned(), Instant::now()));
            if queue.waiting.len() == BATCH_SIZE {
                queue.flush(&self.tx);
            }
        }
    }

    fn fail_llm(&mut self, key: String) {
        if self.retry_at.is_none() {
            self.retry_at = Some(Instant::now() + Duration::from_secs(60));
        }
        self.failed.insert(key.clone());
        for old in self.cache.insert(key.clone(), key) {
            self.evict(&old);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub(super) fn poll_llm(&mut self) -> bool {
        loop {
            let line = match self.rx.try_recv() {
                Ok(line) => line,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            };
            let Ok(batch) = serde_json::from_str::<BatchResult>(&line) else {
                return false;
            };
            let queue = self.llm.as_mut().unwrap();
            let Some(job) = queue.sent.remove(&batch.id) else {
                return false;
            };
            queue.limit.lock().unwrap().active -= 1;
            if job.obsolete {
                continue;
            }
            if job.keys.len() != batch.replies.len() {
                return false;
            }
            let mut transient = Vec::new();
            for (key, mut report) in job.keys.into_iter().zip(batch.replies) {
                let text = std::mem::take(&mut report.text);
                if report.status == 2 && !crate::contract::valid_online_text(&key, &text) {
                    report.status = 12;
                }
                if report.status == 2 {
                    for old in self.cache.insert(key, text) {
                        self.evict(&old);
                    }
                    self.revision = self.revision.wrapping_add(1);
                } else {
                    let queue = self.llm.as_mut().unwrap();
                    queue.pause(report.status, report.retry);
                    match (job.attempt, report.status) {
                        // Retry malformed, missing or rejected translations in isolation.
                        (Attempt::Incoming, 12) => queue.retries.push_back(vec![key]),
                        // Do not multiply request volume after a provider outage or 429.
                        (Attempt::Incoming, 9 | 11 | 13) => transient.push(key),
                        _ => self.fail_llm(key),
                    }
                }
                crate::online::observe(self.remote.unwrap(), &report);
                self.report = Some(report);
            }
            if !transient.is_empty() {
                self.llm.as_mut().unwrap().retries.push_back(transient);
            }
        }
        let queue = self.llm.as_mut().unwrap();
        if queue
            .sent
            .values()
            .any(|job| job.started.elapsed() > Duration::from_secs(45))
        {
            return false;
        }
        queue.flush(&self.tx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Profile, Reply};

    fn route() -> Route {
        let mut profile = Profile::preset(10);
        profile.url = "https://queue.invalid/v1".into();
        Route {
            profile,
            pair: "en-ru".into(),
            probe: false,
            catalog: false,
            cpu: false,
            fallback: None,
        }
    }

    fn result(batch: &Batch, text: &str, status: u32) -> String {
        let replies = batch
            .items
            .iter()
            .map(|_| Reply {
                status,
                text: text.into(),
                ..Default::default()
            })
            .collect();
        serde_json::to_string(&BatchResult {
            id: batch.id,
            replies,
        })
        .unwrap()
    }

    #[test]
    fn chat_reserves_a_slot_for_drafts_and_completions_are_keyed() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, replies) = super::super::tests::ready_service(false);
        let (mut draft, live, answers) = super::super::tests::ready_service(false);
        let route = route();
        for service in [&mut chat, &mut draft] {
            service.llm = Queue::new(&route);
            service.remote = Some(10);
        }
        for i in 0..32 {
            let text = format!("message{i}");
            chat.request(&text);
            chat.request(&text);
        }
        let jobs: Vec<Batch> = requests
            .try_iter()
            .map(|(line, _, _)| serde_json::from_str(&line).unwrap())
            .collect();
        assert_eq!(jobs.len(), 3);
        assert!(jobs.iter().all(|job| job.items.len() == 8));
        draft.draft("new draft");
        let immediate: Batch = serde_json::from_str(&live.try_recv().unwrap().0).unwrap();
        assert_eq!(immediate.items, ["new draft"]);
        draft.draft("newer draft");
        assert!(live.try_recv().is_err());
        replies.send(result(&jobs[2], "third", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.cache["message16"], "third");
        assert!(!chat.cache.contains_key("message0"));
        assert!(requests.try_recv().is_err());
        draft.reset_decoder();
        answers.send(result(&immediate, "stale", 2)).unwrap();
        assert!(draft.poll() && draft.cache.is_empty());
        assert!(chat.poll());
        assert_eq!(requests.try_iter().count(), 1);
        replies.send(result(&jobs[0], "", 9)).unwrap();
        assert!(chat.poll());
        draft.draft("rate limited");
        assert!(draft.poll());
        assert!(live.try_recv().is_err());
        assert!(draft.failed.contains("rate limited"));
    }

    #[test]
    fn invalid_rows_retry_once_without_discarding_successes_or_new_chat() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, replies) = super::super::tests::ready_service(false);
        chat.llm = Queue::new(&route());
        chat.remote = Some(10);
        let next = || -> Batch { serde_json::from_str(&requests.try_recv().unwrap().0).unwrap() };
        for i in 0..8 {
            chat.request(&format!("row{i}"));
        }
        let first = next();
        let mut partial: BatchResult = serde_json::from_str(&result(&first, "км/ч", 2)).unwrap();
        partial.replies[1].status = 12;
        partial.replies[1].text.clear();
        partial.replies[5].text = "unexpected /command".into();
        replies
            .send(serde_json::to_string(&partial).unwrap())
            .unwrap();
        assert!(chat.poll());
        let retry = next();
        assert_eq!(retry.items, ["row1"]);
        assert!(chat.failed.is_empty());
        for i in 0..8 {
            let key = format!("row{i}");
            chat.request(&key);
            if !matches!(i, 1 | 5) {
                assert_eq!(chat.cache[&key], "км/ч");
            }
        }
        for i in 0..8 {
            chat.request(&format!("fresh{i}"));
        }
        let fresh = next();
        assert_eq!(
            fresh.items,
            (0..8).map(|i| format!("fresh{i}")).collect::<Vec<_>>()
        );
        replies.send(result(&retry, "recovered", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.cache["row1"], "recovered");
        let last = next();
        assert_eq!(last.items, ["row5"]);
        replies.send(result(&last, "", 12)).unwrap();
        replies.send(result(&fresh, "done", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.failed.len(), 1);
        assert!(chat.failed.contains("row5"));
        assert_eq!(chat.cache["fresh7"], "done");
        assert!(!chat.busy() && requests.try_recv().is_err());
    }

    #[test]
    fn rate_limit_retains_waiting_rows_and_retries_only_unanswered_ids() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, replies) = super::super::tests::ready_service(false);
        chat.llm = Queue::new(&route());
        chat.remote = Some(10);
        for i in 0..8 {
            chat.request(&format!("row{i}"));
        }
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        chat.request("waiting");
        let mut limited: BatchResult = serde_json::from_str(&result(&batch, "", 9)).unwrap();
        limited.replies[0] = Reply {
            status: 2,
            text: "done".into(),
            ..Reply::default()
        };
        replies
            .send(serde_json::to_string(&limited).unwrap())
            .unwrap();
        assert!(chat.poll());
        chat.request("during pause");
        chat.request("waiting");
        assert!(chat.poll());
        assert!(requests.try_recv().is_err() && chat.failed.is_empty());
        assert_eq!(chat.cache["row0"], "done");
        let queue = chat.llm.as_mut().unwrap();
        assert_eq!(queue.waiting.len(), 2);
        assert!(queue.blocked());
        queue.paused = None;
        queue.limit.lock().unwrap().resume = None;
        queue.waiting[0].1 -= WINDOW;
        assert!(chat.poll());
        let retry: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        let waiting: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(retry.items, batch.items[1..]);
        assert_eq!(waiting.items, ["waiting", "during pause"]);
        replies.send(result(&waiting, "queued", 2)).unwrap();
        replies.send(result(&retry, "recovered", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.cache["row7"], "recovered");
        assert_eq!(chat.cache["waiting"], "queued");
        assert_eq!(chat.cache["during pause"], "queued");
        assert!(!chat.busy() && chat.failed.is_empty());
    }

    #[test]
    fn low_token_limits_and_long_messages_shrink_batches() {
        let mut route = route();
        route.profile.tokens = 32;
        let mut queue = Queue::new(&route).unwrap();
        for _ in 0..8 {
            queue
                .waiting
                .push_back(("Hello".to_owned(), Instant::now()));
        }
        assert_eq!(queue.group(), 1);
        queue.tokens = 256;
        assert_eq!(queue.group(), 8);
        queue.waiting[0].0 = "a".repeat(900);
        assert_eq!(queue.group(), 1);
    }
}
