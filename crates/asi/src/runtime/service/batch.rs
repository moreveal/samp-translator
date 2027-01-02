//! Bounded online work per connection. Only the session thread touches the queue.
use super::*;
use crate::contract::{Batch, BatchResult, PARALLEL, PartialRows, ReadyRow, Reference, Route};
use crate::dictionary::Claim;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, Weak};

#[derive(Default)]
struct Limit {
    active: usize,
    resume: Option<Instant>,
}

const MIN_CHAT_WINDOW: Duration = Duration::from_millis(50);
const CHAT_WINDOW: Duration = Duration::from_millis(300);
// A UI redraw can span several 250 us admission ticks. Allow one 60 Hz
// frame for related fields without extending the first field's deadline.
const INTERFACE_WINDOW: Duration = Duration::from_millis(16);
const ROW_OVERHEAD: usize = 16;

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

#[path="study.rs"]
mod study;

struct Sent {
    study:Option<[u8;32]>,
    epoch:u64,
    dictionary: Option<Claim>,
    dictionary_only: bool,
    keys: Vec<String>,
    attempt: Attempt,
    started: Instant,
    obsolete: bool,
    published: std::collections::BTreeSet<usize>,
}

struct RetryBatch {
    parent: u64,
    keys: Vec<String>,
    partial: PartialRows,
    dictionary: Option<Claim>,
    dictionary_only: bool,
}


pub(super) struct Queue {
    study:study::Study,
    waiting: VecDeque<(String, bool)>,
    // Bound a final reply to its original cache scope. Early SSE rows and
    // out-of-scope uses of a session answer cannot populate disk storage.
    memory: HashMap<String, crate::memory::Ticket>,
    dispatched: HashMap<String, crate::memory::Ticket>,
    restored: Vec<(String,String)>,
    arrivals: VecDeque<Instant>,
    collect_until: Option<Instant>,
    observed: Option<(u64, Vec<String>)>,
    draft_revision: Option<(u32,u16)>,
    command: Option<crate::contract::CommandBudget>,
    fields: HashMap<String, crate::contract::Field>,
    surface: u16,
    references: VecDeque<(Option<crate::contract::Field>, String)>,
    reserve_foreground: bool,
    retries: VecDeque<RetryBatch>,
    sent: HashMap<u64, Sent>,
    limit: Arc<Mutex<Limit>>,
    pub(super) log: Option<PathBuf>,
    provider: usize,
    tokens: usize,
    paused: Option<Instant>,
}

impl Drop for Queue {
    fn drop(&mut self) {
        self.limit.lock().unwrap().active -= self.sent.len();
    }
}

// Renumber ephemeral document IDs by first occurrence while preserving which
// fields share an owner. The request ID and transient credentials are excluded.
fn envelope_key(batch: &Batch) -> Option<[u8; 32]> {
    if batch.items.len() == 1
        && batch.context.is_empty()
        && batch.dictionary.is_empty()
        && batch.retry.is_empty()
    {
        return None;
    }
    let mut owners = HashMap::new();
    let mut normalize = |mut field: crate::contract::Field| {
        let next = owners.len() as u32;
        field.document = *owners.entry(field.document).or_insert(next);
        field
    };
    let fields: Vec<_> = batch
        .fields
        .iter()
        .map(|field| field.map(&mut normalize))
        .collect();
    let context: Vec<_> = batch
        .context
        .iter()
        .map(|r| (&r.text, &r.prefix, r.field.map(&mut normalize)))
        .collect();
    let bytes = serde_json::to_vec(&(
        &batch.items,
        fields,
        context,
        &batch.dictionary,
        &batch.categories,
        &batch.retry,
        batch.surface,
    ))
    .expect("serializable request fields");
    Some(Sha256::digest(bytes).into())
}

impl Queue {
    fn is_chat(&self) -> bool {
        matches!(self.surface, 1 | 512)
    }

    pub(super) fn is_llm(&self) -> bool {
        matches!(self.provider, 2..=10)
    }

    pub fn new(route: &Route) -> Option<Self> {
        if route.probe
            || route.cpu
            || route.fallback.is_some()
            || !matches!(route.profile.id, 1..=14 | 16)
        {
            return None;
        }
        Some(Self {
            study:study::Study::new(route),
            waiting: Default::default(),
            memory: Default::default(),
            dispatched: Default::default(),
            restored: vec![],
            arrivals: Default::default(),
            collect_until: None,
            observed: None,
            draft_revision: None,
            command: None,
            fields: Default::default(),
            surface: 0,
            references: VecDeque::new(),
            reserve_foreground: false,
            retries: Default::default(),
            sent: Default::default(),
            limit: limit(route),
            log: None,
            provider: route.profile.id,
            tokens: route.profile.tokens as usize,
            paused: None,
        })
    }

    pub fn reset(&mut self) {
        self.memory.clear();
        self.dispatched.clear();
        self.restored.clear();
        self.waiting.clear();
        self.arrivals.clear();
        self.collect_until = None;
        self.observed = None;
        self.fields.clear();
        self.references.clear();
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
            || self.retries.iter().flat_map(|retry| &retry.keys).any(|s| s == key)
            || self
                .sent
                .values()
                .any(|s| !s.obsolete && s.keys.iter().any(|k| k == key))
    }

    // Cap the whole completion at the player's limit, including the JSON envelope.
    fn group(&self) -> (usize, bool) {
        let limit = crate::contract::group_limit(self.provider);
        let mut budget = self.tokens;
        let mut count = 0;
        let mut bytes = 0;
        let mut chars = 0;
        // An urgent reply should not wait for another history-sized response.
        let urgent = self.waiting.front().is_some_and(|entry| entry.1);
        for (text, fresh) in self.waiting.iter().take(limit) {
            if urgent && !fresh {
                break;
            }
            if crate::contract::array_field(self.provider).is_some() {
                chars += text.chars().count();
                bytes += serde_json::to_string(text).unwrap().len() + 1;
                // Bound input to one response buffer as well. Yandex Cloud
                // measures the combined source in characters.
                if (self.provider == 1 && chars > 10_000) || bytes > crate::contract::RESPONSE_BYTES
                {
                    break;
                }
                count += 1;
                continue;
            }
            bytes += text.len();
            if bytes > crate::contract::LLM_INPUT_BYTES {
                break;
            }
            let runs = if text.starts_with(crate::alignment::ALIGNED) {
                text.split('\x1f').count()
            } else {
                0
            };
            let estimate =
                ROW_OVERHEAD * (1 + runs) + text.chars().count().div_ceil(2);
            if estimate > budget {
                break;
            }
            budget -= estimate;
            count += 1;
        }
        let full = count == limit || count < self.waiting.len()
            || (self.is_llm() && (budget <= ROW_OVERHEAD || bytes >= crate::contract::LLM_INPUT_BYTES));
        (count.max(1), full)
    }

    fn context(&self, keys: &[String], attempt: Attempt) -> Vec<Reference> {
        if !self.is_llm() {
            return vec![];
        }
        if attempt == Attempt::Draft {
            return match self.surface {
                64 | 128 => crate::online::draft_context(self.surface, keys),
                _ => vec![],
            };
        }
        // A separate dictionary connection gets the current burst only, never
        // additional history or player prefixes from another connection.
        if self.surface == 1 {
            return crate::online::chat_context(keys);
        }
        self.references.iter()
            .filter(|(field, text)| {
                !keys.contains(text) && keys.iter().any(|key| {
                    self.fields.get(key).map(|f| f.document) == field.map(|f| f.document)
                })
            })
            .map(|(field, text)| Reference { field: *field, text: text.clone(), prefix: None })
            .collect()
    }

    fn record(&self, id: u64, details: std::fmt::Arguments<'_>) {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        let Some(path) = &self.log else { return };
        // Keep diagnostics bounded even during a long session. Never log payloads.
        if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path)
            && file.metadata().is_ok_and(|m| m.len() < 2 * 1024 * 1024)
        {
            let ms = START.elapsed().as_millis();
            let line = format!("online +{ms}ms batch={id} {details}\n");
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn send(
        &mut self,
        keys: Vec<String>,
        tx: &SyncSender<(String, bool, bool)>,
        attempt: Attempt,
    ) -> bool {
        let mut limit = self.limit.lock().unwrap();
        // Keep one slot free for a draft even when chat history is full.
        let background = self.reserve_foreground
            && attempt != Attempt::Draft
            && (attempt == Attempt::Retry || !self.waiting.front().is_some_and(|x| x.1));
        if limit.active
            >= PARALLEL - usize::from(attempt != Attempt::Draft) - usize::from(background)
        {
            return false;
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let retry = self.retries.front().filter(|_| attempt == Attempt::Retry);
        let missing = retry.and_then(|r| r.dictionary.as_ref());
        let dictionary = if let Some(claim) = missing {
            claim.pending()
        } else if self.is_llm() && (crate::contract::incoming_surface(self.surface) || self.surface == 512)
            && attempt == Attempt::Incoming {
            crate::dictionary::request(&keys, self.observed.as_ref())
        } else { None };
        let dictionary_only = self.surface == 512 || retry.is_some_and(|r| r.dictionary_only);
        if dictionary_only && dictionary.is_none() {
            return true;
        }
        let partial = retry.map(|r| r.partial.clone()).unwrap_or_default();
        let mut context = if partial.is_empty() { self.context(&keys, attempt) } else { vec![] };
        if let Some(claim) = &dictionary {
            for text in &claim.siblings {
                if !context.iter().any(|r| r.text == *text) {
                    context.push(Reference { text: text.clone(), ..Default::default() });
                }
            }
        }
        let mut batch = Batch {
            example:None,
            retry: partial,
            categories: dictionary.as_ref().map(Claim::categories).unwrap_or_default(),
            dictionary: dictionary.as_ref().map(|c| c.names.clone()).unwrap_or_default(),
            command: self.command.filter(|_| attempt == Attempt::Draft && self.surface == 64),
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            surface: if dictionary_only { 512 } else { self.surface },
            context,
            fields: if self.fields.is_empty() {
                vec![]
            } else {
                keys.iter().map(|k| self.fields.get(k).copied()).collect()
            },
            items: keys,
        };
        // The envelope becomes immutable here. Include sibling targets, split
        // headings, partial retries and dictionary evidence, excluding the RPC ID.
        if self.is_llm() && !dictionary_only && matches!(attempt,Attempt::Incoming|Attempt::Retry) {
            let envelope = envelope_key(&batch);
            let mut hits = Vec::new();
            for key in &batch.items {
                self.dispatched.remove(key);
                let Some(ticket) = self.memory.get_mut(key) else {
                    continue;
                };
                *ticket = ticket.at_dispatch();
                let t = *ticket;
                let bound = envelope.map_or(t, |h| t.bind(h));
                self.dispatched.insert(key.clone(), bound);
                if envelope.is_some() && dictionary.is_none() {
                    match bound.lookup() {
                        crate::memory::Lookup::Hit(value)
                            if crate::alignment::validate_llm(key, &value) =>
                        {
                            hits.push((key.clone(), value))
                        }
                        crate::memory::Lookup::Hit(_) => bound.reject(),
                        crate::memory::Lookup::Pending => return false,
                        _ => {}
                    }
                }
            }
            if hits.len() == batch.items.len() {
                drop(limit);
                for (key, value) in &hits {
                    self.dispatched[key].record(key,value, true);
                    let field = self.fields.remove(key);
                    if self.surface == 2 {
                        self.remember_heading(field, key);
                    }
                }
                self.restored.extend(hits);
                return true;
            }
        }
        let study=if attempt==Attempt::Incoming && self.is_llm() && !dictionary_only
            && dictionary.is_none() && limit.active==0 && self.waiting.len()<=batch.items.len()
            && self.retries.is_empty() && crate::contract::incoming_surface(self.surface) {
            if batch.items.iter().any(|key|self.memory.get(key).is_some_and(|t|t.corrected()) ||
                self.dispatched.get(key).is_some_and(|t|t.corrected())) {None}
            else { self.study.propose(&mut batch) }
        } else {None};
        if !serde_json::to_string(&batch).is_ok_and(|line| tx.try_send((line, false, false)).is_ok()) {
            if attempt == Attempt::Incoming && let Some(claim) = &dictionary {
                claim.release();
            }
            return false;
        }
        limit.active += 1;
        drop(limit);
        let parent = retry.map_or(0, |r| r.parent);
        self.record(batch.id, format_args!(
            "sent surface={} rows={} retry_of={parent} commands={} retained_fields={}",
            batch.surface, batch.items.len(), batch.dictionary.len(),
            batch.retry.values().flatten().filter(|v| v.is_some()).count()
        ));
        // Only split dialogs need references from an earlier request.
        if self.surface == 2 && attempt == Attempt::Incoming && self.is_llm() {
            for key in &batch.items {
                self.remember_heading(self.fields.get(key).copied(), key);
            }
        }
        self.sent.insert(
            batch.id,
            Sent {
                study, epoch:crate::memory::epoch(),
                dictionary,
                dictionary_only,
                keys: batch.items,
                attempt,
                started: Instant::now(),
                obsolete: false,
                published: Default::default(),
            },
        );
        true
    }

    fn chat_arrival(&mut self, now: Instant) {
        while self.arrivals.front().is_some_and(|&t| now - t >= Duration::from_secs(1)) {
            self.arrivals.pop_front();
        }
        if self.waiting.is_empty() {
            let delay = Duration::from_millis(30 * self.arrivals.len() as u64).clamp(MIN_CHAT_WINDOW, CHAT_WINDOW);
            self.collect_until = Some(now + delay);
        }
        if self.arrivals.len() == 10 {
            self.arrivals.pop_front();
        }
        self.arrivals.push_back(now);
    }

    fn retry_translation(&mut self, keys: Vec<String>, parent: u64, dictionary: Option<Claim>, partial: PartialRows) {
        // Vocabulary alone must never be ahead of a visible translation.
        let index = self.retries.partition_point(|r| !r.dictionary_only);
        self.retries.insert(index, RetryBatch { parent, keys, partial, dictionary, dictionary_only: false });
    }

    fn flush(&mut self, tx: &SyncSender<(String, bool, bool)>) {
        if self.blocked() {
            return;
        }
        // Keep capacity for fresh chat when a malformed batch needs several
        // independent retries. Reuse the same connection budget as first attempts.
        if !self.waiting.front().is_some_and(|v| v.1)
            && let Some(retry) = self.retries.front()
            && (!retry.dictionary_only || self.waiting.is_empty())
            && (self.waiting.is_empty() || !self.sent.values().any(|s| s.attempt == Attempt::Retry))
            && self.send(retry.keys.clone(), tx, Attempt::Retry)
        {
            self.retries.pop_front();
        }
        while !self.waiting.is_empty() {
            let (count, full) = self.group();
            // A full batch of history can leave immediately. Never extend
            // the first row's deadline when another frame adds a message.
            if !full
                && self.collect_until.is_some_and(|until| Instant::now() < until)
            {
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
            self.observed = None;
            self.collect_until = None;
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

    fn remember_heading(&mut self, field: Option<crate::contract::Field>, key: &str) {
        use crate::contract::Role;
        if !field.is_some_and(|f| matches!(f.role, Role::Title | Role::Header)) { return; }
        self.references.retain(|(old, _)| *old != field);
        let plain = crate::online::visible_key(key);
        if plain.len() <= 256 {
            self.references.push_back((field, plain.into_owned()));
            if self.references.len() > crate::online::HEADING_LIMIT { self.references.pop_front(); }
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
    pub(crate) fn begin_draft(&mut self) {
        let Some(queue) = self.llm.as_mut().filter(|q| q.is_llm()) else {
            return;
        };
        let revision = crate::online::draft_revision();
        if queue.draft_revision != revision {
            queue.draft_revision = revision;
            self.reset_decoder();
        }
    }

    pub(crate) fn rule_allowed(&self,surface:u16,key:&str)->bool{
        self.llm.as_ref().is_none_or(|q|q.study.allowed(surface,key))
    }

    pub(crate) fn independent_row(&self, key: &str) -> bool {
        self.llm.as_ref().is_some_and(|q| {
            !q.study.guided(key) && q.dispatched
                .get(key)
                .is_none_or(|bound| q.memory.get(key).is_some_and(|base| base.matches(bound)))
        })
    }

    pub(crate) fn awaiting_row(&self, key: &str) -> bool {
        self.llm.as_ref().is_some_and(|q| q.contains(key))
    }

    pub(crate) fn bound_ticket(&self,key:&str)->Option<crate::memory::Ticket>{
        self.llm.as_ref().and_then(|q|q.dispatched.get(key).copied()).or_else(||self.local_tickets.get(key).copied())
    }
    pub(crate) fn invalidate_row(&mut self, key: &str) {
        if let Some(ticket) = self
            .llm
            .as_ref()
            .and_then(|q| q.dispatched.get(key))
            .copied()
            .or_else(|| crate::memory::ticket(&self.memory_route, self.memory_llm(), self.field, key))
        {
            ticket.reject();
        }
        if let Some(queue)=self.llm.as_mut() { queue.study.forget(queue.surface,key); }
        self.evict(key);
    }

    pub(crate) fn check_scope(&mut self, key: &str, ticket: &crate::memory::Ticket) {
        if self.cache.contains_slot(key) && (self.bound_ticket(key).is_some_and(|t|t.stale())
            || self.llm.as_ref().is_some_and(|q| q.is_llm() && !q.memory.get(key).is_some_and(|t|t.matches(ticket))))
        {
            self.evict(key);
        }
    }

    pub(crate) fn forget_memory(&mut self, key: &str) {
        if let Some(q) = &mut self.llm {
            q.memory.remove(key);
            q.dispatched.remove(key);
        }
    }

    pub(crate) fn bind_memory(&mut self, key: &str, ticket: crate::memory::Ticket) {
        if let Some(q) = &mut self.llm {
            if q.memory.len() < ANSWER_COUNT * 2 {
                if !q.is_llm() {
                    q.dispatched.insert(key.to_owned(), ticket);
                }
                q.memory.insert(key.to_owned(), ticket);
            }
        } else if self.local_tickets.len() < ANSWER_COUNT {
            self.local_tickets.insert(key.to_owned(), ticket);
        }
    }

    pub(crate) fn cached_heading(&mut self, key: &str) {
        if self.selected == 2 && let Some(q) = &mut self.llm && q.is_llm() {
            if q.surface == 0 { q.surface = 2; }
            if q.surface == 2 { q.remember_heading(self.field, key); }
        }
    }

    // Let the real chat queue claim the names before a cache hit or a skipped
    // translation falls back to dictionary-only collection.
    pub(crate) fn collecting_chat(&mut self, epoch: u64, rows: &[String]) -> bool {
        let worker = match self.paths.get_mut(&1) {
            Some(path) => path.as_mut(),
            None => self,
        };
        if !worker.ready {
            return true;
        }
        let Some(q) = worker.llm.as_mut().filter(|q| q.surface == 1 && q.is_llm()) else {
            return false;
        };
        if q.waiting.is_empty() {
            return false;
        }
        if !q.observed.as_ref().is_some_and(|(e, batch)| *e == epoch && batch == rows) {
            q.observed = Some((epoch, rows.to_vec()));
        }
        true
    }

    // The same text can have a different budget after a command or page change.
    // Invalidate only the outgoing LLM path, including any late replies.
    pub(crate) fn command_budget(&mut self, budget: Option<crate::contract::CommandBudget>) -> bool {
        let Some(queue) = self.llm.as_mut().filter(|q| q.is_llm()) else { return false };
        if queue.command != budget {
            queue.command = budget;
            self.reset_decoder();
        }
        true
    }

    pub(super) fn enqueue_llm(&mut self, key: &str, live: bool) {
        let queue = self.llm.as_mut().unwrap();
        if queue.surface != self.selected {
            queue.references.clear();
            queue.surface = self.selected;
            queue.arrivals.clear();
            queue.observed = None;
            queue.collect_until = None;
        }
        if queue.contains(key) {
            if self.fresh
                && let Some(index) = queue
                    .waiting
                    .iter()
                    .position(|(k, fresh)| !fresh && k == key)
                && let Some((key, _)) = queue.waiting.remove(index)
            {
                queue.waiting.push_front((key, true));
            }
            return;
        }
        if live {
            // Never replay an editor revision after the player changes it.
            if queue.blocked() {
                self.fail_llm(key.to_owned());
            } else {
                queue.send(vec![key.to_owned()], &self.tx, Attempt::Draft);
            }
        } else if queue.waiting.len() + queue.retries.iter().map(|r| r.keys.len()).sum::<usize>()
            < ANSWER_COUNT
        {
            self.admitted = self.admitted.wrapping_add(1);
            if queue.is_llm() {
                if queue.is_chat() {
                    queue.chat_arrival(Instant::now());
                } else if queue.surface == 16 && queue.waiting.is_empty() {
                    queue.collect_until = Some(Instant::now() + INTERFACE_WINDOW);
                }
            }
            queue.reserve_foreground = self.selected != 0;
            if let Some(field) = self.field {
                queue.fields.insert(key.to_owned(), field);
            }
            if self.fresh {
                queue.waiting.push_front((key.to_owned(), true));
            } else {
                queue.waiting.push_back((key.to_owned(), false));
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

    fn store_row(&mut self, key: String, text: String) {
        for old in self.cache.insert(key, text) {
            self.evict(&old);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn publish_row(&mut self, row: ReadyRow) -> bool {
        let queue = self.llm.as_ref().unwrap();
        let Some(job) = queue.sent.get(&row.id) else { return false };
        if job.obsolete || job.published.contains(&row.index) { return true; }
        if !queue.is_llm() || !crate::contract::incoming_surface(queue.surface)
            || job.dictionary_only || job.attempt == Attempt::Draft
        {
            return false;
        }
        let Some(key) = job.keys.get(row.index).cloned() else { return false };
        if queue.dispatched.get(&key).is_some_and(|t|t.stale()) || !self.accept(&key, &row.text) { return true; }
        let queue = self.llm.as_mut().unwrap();
        let job = queue.sent.get_mut(&row.id).unwrap();
        job.published.insert(row.index);
        let n = job.published.len();
        let total = job.keys.len();
        let ms = job.started.elapsed().as_millis();
        if n == 1 || n == total {
            queue.record(row.id, format_args!("stream ready={n}/{total} elapsed_ms={ms}"));
        }
        self.store_row(key, row.text);
        true
    }

    pub(super) fn poll_llm(&mut self) -> bool {
        loop {
            let line = match self.rx.try_recv() {
                Ok(line) => line,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            };
            if let Some(data) = line.strip_prefix("ROW ") {
                let Ok(row) = serde_json::from_str::<ReadyRow>(data) else { return false };
                if !self.publish_row(row) { return false; }
                continue;
            }
            let Ok(batch) = serde_json::from_str::<BatchResult>(&line) else {
                return false;
            };
            let queue = self.llm.as_mut().unwrap();
            let Some(job) = queue.sent.remove(&batch.id) else {
                return false;
            };
            queue.limit.lock().unwrap().active -= 1;
            if job.obsolete {
                queue.record(batch.id, format_args!("discarded obsolete"));
                continue;
            }
            if job.keys.len() != batch.replies.len() {
                return false;
            }
            if job.epoch==crate::memory::epoch() && job.study.is_none() && queue.is_llm()
                && job.attempt==Attempt::Incoming && !job.dictionary_only {
                for r in &batch.replies {if r.status==2 {crate::memory::earn(r.tokens);}}
            }
            let mut retry_dictionary = None;
            if let Some(mut claim) = job.dictionary {
                let expected = claim.names.len();
                let returned = batch.commands.len();
                let added = crate::dictionary::record(&mut claim, batch.commands);
                let missing = claim.names.len();
                let retry = missing > 0 && job.attempt == Attempt::Incoming && batch.replies.iter()
                    .any(|r| matches!(r.status, 2 | 9 | 11 | 12 | 13));
                queue.record(batch.id, format_args!(
                    "dictionary requested={expected} returned={returned} added={added} missing={missing} retry={retry}"
                ));
                if retry && !job.dictionary_only && batch.replies.iter().all(|r| matches!(r.status, 9 | 11 | 13)) {
                    // A connection failure already retries the entire translation.
                    // Keep both tasks together, including after rate limiting.
                    retry_dictionary = Some(claim);
                } else if retry {
                    // Retain every original heading and sibling. Retry only
                    // missing names, without translating or publishing rows again.
                    queue.retries.push_back(RetryBatch {
                        partial: PartialRows::new(),
                        parent: batch.id, keys: job.keys.clone(), dictionary: Some(claim), dictionary_only: true,
                    });
                }
                if job.dictionary_only {
                    for report in batch.replies {
                        if report.status != 2 {
                            queue.pause(report.status, report.retry);
                        }
                        crate::online::observe(self.remote.unwrap(), &report);
                    }
                    queue.record(batch.id, format_args!("dictionary done elapsed_ms={}",job.started.elapsed().as_millis()));
                    continue;
                }
            }
            let mut grouped_retry = Vec::new();
            let mut partial = PartialRows::new();
            let mut accepted = 0;
            let mut retry_rows = 0;
            let mut failures = std::collections::BTreeMap::new();
            for (index, (key, mut report)) in job.keys.into_iter().zip(batch.replies).enumerate() {
                if self.llm.as_ref().unwrap().dispatched.get(&key).is_some_and(|t|t.stale()){
                    self.evict(&key);
                    self.revision=self.revision.wrapping_add(1);
                    continue;
                }
                let text = std::mem::take(&mut report.text);
                let published = job.published.contains(&index);
                let rejected = report.status == 2 && !self.accept(&key, &text);
                if rejected {
                    report.status = 12;
                }
                if job.attempt != Attempt::Incoming || !matches!(report.status, 9 | 11 | 12 | 13) {
                    self.llm.as_mut().unwrap().fields.remove(&key);
                }
                if report.status == 2 {
                    accepted += 1;
                    if job.epoch==crate::memory::epoch() && job.attempt==Attempt::Incoming && crate::memory::assisted()
                        && job.study.is_none_or(|_|index==0) {
                        let queue=self.llm.as_mut().unwrap();
                        let hint=job.study.filter(|_|index==0);
                        if let Some(anchor)=queue.study.learn(queue.surface,&key,&text,hint,report.advice.as_deref()){
                            self.structure.templates.suggest(queue.surface,anchor);
                        }
                    }
                    if job.attempt != Attempt::Draft
                        && let Some(ticket) = self.llm.as_ref().unwrap().dispatched.get(&key) {
                        ticket.record(&key,&text, false);
                    }
                    if !published || self.cache.get(&key) != Some(&text) {
                        self.store_row(key, text);
                    } else if self.selected == 1 {
                        // Promote an unchanged streamed chat answer before
                        // the next arrival changes the contextual lookup.
                        self.revision = self.revision.wrapping_add(1);
                    }
                } else {
                    if published {
                        // A later duplicate ID or refusal invalidates the early row.
                        self.evict(&key);
                        self.revision = self.revision.wrapping_add(1);
                    }
                    let queue = self.llm.as_mut().unwrap();
                    queue.pause(report.status, report.retry);
                    let command_row = report.status == 12 && queue.is_llm() && key.contains('/')
                        && samp_text::Document::commands_in(&crate::online::visible_key(&key)).next().is_some();
                    let reason = match report.status {
                        9 => "rate_limit",
                        11 => "server_error",
                        12 if rejected => "local_validation",
                        12 if command_row => "invalid_command_row",
                        12 => "invalid_response",
                        13 => "connection",
                        _ => "other",
                    };
                    *failures.entry((reason, report.status)).or_insert(0usize) += 1;
                    match (job.attempt, report.status) {
                        // Keep a rejected help list together on its one retry, without
                        // asking for dictionary actions again.
                        (Attempt::Incoming, 12) if command_row => {
                            partial.insert(grouped_retry.len(), std::mem::take(&mut report.partial));
                            grouped_retry.push(key);
                        }
                        // Retry malformed, missing or rejected translations in isolation.
                        (Attempt::Incoming, 12) => {
                            retry_rows += 1;
                            queue.retry_translation(vec![key], batch.id, None, PartialRows::new());
                        }
                        // Do not multiply request volume after a provider outage or 429.
                        (Attempt::Incoming, 9 | 11 | 13) => grouped_retry.push(key),
                        _ => self.fail_llm(key),
                    }
                }
                crate::online::observe(self.remote.unwrap(), &report);
                self.report = Some(report);
            }
            let queue = self.llm.as_mut().unwrap();
            retry_rows += grouped_retry.len();
            if !failures.is_empty() && let Some(stats) = batch.fields {
                let format = if stats.keyed { "keyed" } else { "pairs" };
                queue.record(batch.id, format_args!(
                    "response format={format} fields={} parsed={} missing={} invalid={} duplicate={} command_mismatch={} empty={} wrong_type={}",
                    stats.expected, stats.parsed, stats.missing, stats.invalid, stats.duplicate,
                    stats.commands, stats.empty, stats.wrong_type
                ));
            }
            queue.record(batch.id, format_args!(
                "done ok={accepted} retry_rows={retry_rows} elapsed_ms={} streamed={}", job.started.elapsed().as_millis(), job.published.len()
            ));
            for ((reason, status), rows) in failures {
                queue.record(batch.id, format_args!("failure reason={reason} status={status} rows={rows}"));
            }
            if !grouped_retry.is_empty() {
                queue.retry_translation(grouped_retry, batch.id, retry_dictionary, partial);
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
        for (key,value) in std::mem::take(&mut queue.restored) {
            self.store_row(key,value);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{Profile, Reply};

    fn route() -> Route {
        let mut profile = Profile::preset(10);
        // Eight 9-character fixture rows including the per-row envelope.
        profile.tokens = 8 * (ROW_OVERHEAD as u32 + 5);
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
            .map(|key| Reply {
                status,
                text: if status == 2 {
                    let suffix = &key[key.trim_end_matches(|c: char| c.is_ascii_digit()).len()..];
                    format!("{text}{suffix}")
                } else {
                    text.into()
                },
                ..Default::default()
            })
            .collect();
        serde_json::to_string(&BatchResult {
            fields: None,
            commands: vec![],
            id: batch.id,
            replies,
        })
        .unwrap()
    }

    #[test]
    fn interface_fields_share_a_bounded_window_without_delaying_other_surfaces() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut ui, sent, _replies) = super::super::tests::ready_llm(16);
        let before = Instant::now();
        ui.request("Heading");
        let first = ui.llm.as_ref().unwrap().collect_until.unwrap();
        assert!(first >= before + INTERFACE_WINDOW && first <= Instant::now() + INTERFACE_WINDOW);
        let deadline = Instant::now() + Duration::from_secs(30);
        ui.llm.as_mut().unwrap().collect_until = Some(deadline);
        for text in ["First", "Second", "Second", "Third"] {
            ui.request(text);
            let queue = ui.llm.as_mut().unwrap();
            assert_eq!(queue.collect_until, Some(deadline));
            queue.flush(&ui.tx);
            assert!(sent.try_recv().is_err());
        }
        let queue = ui.llm.as_mut().unwrap();
        queue.collect_until = Some(Instant::now());
        queue.flush(&ui.tx);
        let batch: Batch = serde_json::from_str(&sent.try_recv().unwrap().0).unwrap();
        assert_eq!(batch.surface, 16);
        assert_eq!(batch.items, ["Heading", "First", "Second", "Third"]);
        assert!(queue.collect_until.is_none());
        ui.request("Updated");
        assert!(ui.llm.as_ref().unwrap().collect_until.is_some());
        ui.reset_decoder();
        assert!(ui.llm.as_ref().unwrap().collect_until.is_none());

        // The extra collection time only applies to native LLM batches.
        for surface in [2, 4, 8, 32, 256] {
            let (mut other, sent, _answers) = super::super::tests::ready_llm(surface);
            other.request("Title");
            let q = other.llm.as_mut().unwrap();
            assert!(q.collect_until.is_none());
            q.flush(&other.tx);
            assert!(sent.try_recv().is_ok());
        }
    }

    #[test]
    fn chat_waits_at_least_50_ms_unless_the_batch_is_full() {
        let mut config = route();
        config.profile.url = "https://adaptive.invalid/v1".into();
        config.profile.tokens = 8192;
        let mut queue = Queue::new(&config).unwrap();
        let now = Instant::now();
        for n in 0..=12 {
            queue.chat_arrival(now);
            assert_eq!(queue.collect_until, Some(now + Duration::from_millis((30 * n).clamp(50, 300))));
        }
        queue.chat_arrival(now + Duration::from_secs(1));
        assert_eq!(queue.collect_until, Some(now + Duration::from_millis(1050)));
        let (tx, rx) = mpsc::sync_channel(2);
        for i in 0..crate::contract::BATCH_SIZE {
            queue.waiting.push_back((i.to_string(), true));
        }
        queue.flush(&tx);
        assert!(rx.try_recv().is_ok());
        queue.tokens = ROW_OVERHEAD + 1;
        queue.waiting.push_back(("a".into(), true));
        queue.collect_until = Some(now + Duration::from_secs(2));
        queue.flush(&tx);
        assert!(rx.try_recv().is_ok());
    }

    #[test]
    fn chat_window_collects_across_polls_without_sliding_or_delaying_enter() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, _) = super::super::tests::ready_llm(1);
        let (mut draft, live, _answers) = super::super::tests::ready_llm(64);
        let before = Instant::now();
        chat.request("First");
        let until = chat.llm.as_ref().unwrap().collect_until.unwrap();
        assert!(until >= before + MIN_CHAT_WINDOW);
        chat.llm.as_mut().unwrap().collect_until = Some(Instant::now() + Duration::from_secs(30));
        let deadline = chat.llm.as_ref().unwrap().collect_until;
        chat.llm.as_mut().unwrap().flush(&chat.tx);
        assert!(requests.try_recv().is_err());
        chat.request("Second");
        assert_eq!(chat.llm.as_ref().unwrap().collect_until, deadline);
        draft.draft("Send now");
        assert!(live.try_recv().is_ok());
        chat.llm.as_mut().unwrap().collect_until = Some(Instant::now());
        chat.llm.as_mut().unwrap().flush(&chat.tx);
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(batch.items, ["First", "Second"]);
        chat.request("Next");
        assert!(chat.llm.as_ref().unwrap().collect_until.is_some());
        chat.reset_decoder();
        assert!(chat.llm.as_ref().unwrap().collect_until.is_none());
    }

    #[test]
    fn dictionary_claims_all_incoming_surfaces_but_never_outgoing_fields() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap_or_else(|| "target".into()))
            .join(format!("book-surfaces-{}", std::process::id()));
        for surface in [1, 2, 4, 8, 16, 32, 256, 64, 128, 0] {
            crate::dictionary::preview(&root, 70, || {
                let (mut service, requests, _replies) = super::super::tests::ready_llm(surface);
                service.request("Usa /adquirirlicencia, /pagardeposito o /registrarveh");
                service.llm.as_mut().unwrap().collect_until = Some(Instant::now());
                assert!(service.poll());
                let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
                if matches!(surface, 0 | 64 | 128) {
                    assert!(batch.dictionary.is_empty());
                } else {
                    assert_eq!(batch.dictionary, ["/adquirirlicencia", "/pagardeposito", "/registrarveh"]);
                    assert!(batch.categories.iter().any(|name| name == "Транспорт"));
                }
                1
            });
        }
    }

    #[test]
    fn dictionary_uses_the_chat_window_and_retries_only_missing_names() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap_or_else(|| "target".into()))
            .join(format!("book-window-{}", std::process::id()));
        for (surface, cached) in [(1, false), (1, true), (512, false)] {
            crate::dictionary::preview(&root, 70, || {
                let (mut chat, requests, replies) = super::super::tests::ready_llm(surface);
                let mut names = Vec::new();
                let mut rows = Vec::new();
                for n in [2,2,2,1,0,7,8,7,6] {
                    if n == 0 {
                        rows.push("[ Vehicle help ]".to_owned());
                        continue;
                    }
                    let mut line = "[Cars/Bikes]".to_owned();
                    for _ in 0..n {
                        let name = format!("/drive{:02}", names.len());
                        line.push(' ');
                        line.push_str(&name);
                        names.push(name);
                    }
                    rows.push(line);
                }
                rows[0].push_str(" /pay /old /drive00");
                if cached {
                    for row in &rows[4..=5] {
                        chat.cache.insert(row.clone(), "Already translated".into());
                    }
                }
                chat.request(&rows[0]);
                let queue = chat.llm.as_mut().unwrap();
                assert!(queue.collect_until.is_some());
                queue.collect_until = Some(Instant::now() + Duration::from_secs(30));
                for line in &rows[1..] {
                    chat.request(line);
                    assert!(chat.poll());
                    assert!(requests.try_recv().is_err());
                }
                if surface == 1 {
                    assert!(chat.collecting_chat(0, &rows));
                }
                chat.llm.as_mut().unwrap().collect_until = Some(Instant::now());
                assert!(chat.poll());
                let next = || -> Batch { serde_json::from_str(&requests.try_recv().unwrap().0).unwrap() };
                let first = next();
                if cached {
                    assert_eq!(first.items, [&rows[..4], &rows[6..]].concat());
                    assert!(rows[4..=5].iter().all(|row| first.context.iter().any(|r| r.text == *row)));
                } else {
                    assert_eq!(first.items, rows);
                }
                assert_eq!(first.dictionary, names);
                assert_eq!(first.categories, ["Деньги", "Работа", "Связь", "Транспорт"]);
                assert!(crate::dictionary::request(&rows, None).is_none());
                let answer = |batch: &Batch, names: &[String]| {
                    let mut out: BatchResult = serde_json::from_str(&result(batch,"Translated",2)).unwrap();
                    for (reply, source) in out.replies.iter_mut().zip(&batch.items) {
                        reply.text = source.replace("[Cars/Bikes]", "[Vehicles]");
                    }
                    out.commands = names.iter().map(|name|
                        [name.clone(),"Transport".into(),"Drive".into()]).collect();
                    replies.send(serde_json::to_string(&out).unwrap()).unwrap();
                };
                answer(&first, &names[..8]);
                assert!(chat.poll());
                let retry = next();
                assert_eq!(retry.surface, 512);
                assert_eq!(retry.items, first.items);
                assert!(rows.iter().all(|row| retry.items.contains(row) ||
                    retry.context.iter().any(|r| r.text == *row)));
                assert_eq!(retry.dictionary, names[8..]);
                assert!(retry.categories.contains(&"Transport".to_owned()));
                assert_eq!(retry.categories.len(), 5);
                let before = chat.revision;
                answer(&retry, &names[8..]);
                assert!(chat.poll());
                assert_eq!(chat.revision, before);
                assert!(requests.try_recv().is_err());
                assert_eq!(chat.cache.contains_key(&rows[0]), surface == 1);
                let file = std::fs::read(root.join("fixture-commands.json")).unwrap();
                let saved: serde_json::Value = serde_json::from_slice(&file).unwrap();
                assert_eq!(saved["rows"].as_object().unwrap().len(), 8 + 35);
                assert_eq!(saved["rows"]["/drive34"][0], "Transport");
                assert!(saved["rows"].get("/old").is_none());
                if surface == 512 {
                    for row in &rows {
                        chat.request(row);
                    }
                    chat.llm.as_mut().unwrap().collect_until = Some(Instant::now());
                    assert!(chat.poll());
                    assert!(requests.try_recv().is_err());
                    assert!(!chat.busy());
                }
                1
            });
        }
    }

    #[test]
    fn dictionary_stays_in_the_chat_retry_after_a_provider_outage() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap_or_else(|| "target".into()))
            .join(format!("book-retry-{}", std::process::id()));
        crate::dictionary::preview(&root, 70, || {
            let (mut chat, requests, replies) = super::super::tests::ready_llm(1);
            chat.request("[Vehicle help]");
            chat.request("/fuel /trunk");
            let next = || -> Batch { serde_json::from_str(&requests.try_recv().unwrap().0).unwrap() };
            chat.llm.as_mut().unwrap().collect_until = Some(Instant::now());
            assert!(chat.poll());
            let first = next();
            assert_eq!(first.dictionary, ["/fuel", "/trunk"]);
            replies.send(result(&first, "", 11)).unwrap();
            assert!(chat.poll());
            assert!(requests.try_recv().is_err());
            let queue = chat.llm.as_mut().unwrap();
            assert_eq!(queue.retries.len(), 1);
            queue.paused = None;
            assert!(chat.poll());
            let retry = next();
            assert_eq!(retry.surface, 1);
            assert_eq!(retry.items, first.items);
            assert_eq!(retry.dictionary, first.dictionary);
            replies.send(result(&retry, "", 11)).unwrap();
            assert!(chat.poll());
            assert!(!chat.busy());
            1
        });
    }

    #[test]
    fn split_dialog_retains_title_and_retry_field_until_reset() {
        use crate::contract::{Field, Role};
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut s, requests, replies) = super::super::tests::ready_service(false);
        s.remote = Some(10);
        s.selected = 2;
        s.llm = Queue::new(&route());
        let next = || -> Batch { serde_json::from_str(&requests.try_recv().unwrap().0).unwrap() };
        let title = Field { document: 0, role: Role::Title, row: 0, column: 0 };
        let cell = Field { role: Role::Cell, ..title };
        s.field = Some(title);
        s.request("Vehicle");
        assert!(s.poll());
        let first = next();
        replies.send(result(&first, "Car", 2)).unwrap();
        s.field = Some(cell);
        s.request("Drive");
        assert!(s.poll());
        let second = next();
        assert_eq!(second.context, [Reference { field: Some(title), text: "Vehicle".into(), prefix: None }]);
        replies.send(result(&second, "", 12)).unwrap();
        assert!(s.poll());
        let retry = next();
        assert_eq!(retry.fields, [Some(cell)]);
        assert_eq!(retry.context, second.context);
        s.reset_decoder();
        s.request("Open");
        assert!(s.poll());
        assert!(next().context.is_empty());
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
        assert!(chat.poll());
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
        assert_eq!(chat.cache["message16"], "third16");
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
    fn unchanged_stream_completion_refreshes_chat_before_the_next_arrival() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, replies) = super::super::tests::ready_llm(1);
        chat.request("Hello");
        chat.llm.as_mut().unwrap().collect_until = Some(Instant::now());
        assert!(chat.poll());
        let job: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        let row = ReadyRow { id: job.id, index: 0, text: "Welcome".into() };
        replies.send(format!("ROW {}", serde_json::to_string(&row).unwrap())).unwrap();
        assert!(chat.poll() && chat.busy());
        assert_eq!(chat.cache["Hello"], "Welcome");
        let before = chat.revision;
        replies.send(result(&job, "Welcome", 2)).unwrap();
        assert!(chat.poll() && !chat.busy());
        assert_ne!(before, chat.revision);
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn streamed_rows_are_validated_once_and_ignore_late_frames_after_reset() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, replies) = super::super::tests::ready_service(false);
        chat.llm = Queue::new(&route());
        chat.remote = Some(10);
        chat.selected = 1;
        for i in 0..8 { chat.request(&format!("row{i}")); }
        chat.llm.as_mut().unwrap().collect_until = Some(Instant::now());
        assert!(chat.poll());
        let job: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        let publish = |index, text: &str| {
            let row = ReadyRow { id: job.id, index, text: text.into() };
            replies.send(format!("ROW {}", serde_json::to_string(&row).unwrap())).unwrap();
        };
        publish(0, "Injected /command");
        publish(1, "First");
        publish(1, "Second");
        assert!(chat.poll() && chat.busy());
        assert!(!chat.cache.contains_key("row0"));
        assert_eq!(chat.cache["row1"], "First");
        // An unrelated completed line must survive eviction even while
        // another line is streaming. The streamed value can still change.
        chat.memory_route = [0; 32];
        let draw = |service: &mut Service, slot, body: &str| {
            let row = crate::client::Row {
                slot, stamp: 1, body: body.as_bytes().to_vec(),
                prefix: vec![], color: 1, prefix_color: 0,
            };
            crate::view::line(&row, samp_text::Page::Utf8, &[], Some(service))
        };
        chat.cache.insert("Ready".into(), "Stable".into());
        assert_eq!(draw(&mut chat, 1, "Ready").0[0].1, "Stable");
        chat.cache.remove("Ready");
        assert_eq!(draw(&mut chat, 1, "Ready").0[0].1, "Stable");
        assert_eq!(draw(&mut chat, 2, "row1").0[0].1, "First");
        chat.cache.insert("row1".into(), "Revised".into());
        assert_eq!(draw(&mut chat, 2, "row1").0[0].1, "Revised");
        chat.reset_decoder();
        publish(2, "Stale");
        replies.send(result(&job, "Stale", 2)).unwrap();
        assert!(chat.poll() && !chat.busy() && chat.cache.is_empty());
    }

    #[test]
    fn invalid_command_rows_stay_together_and_fall_back_to_the_source() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut chat, requests, replies) = super::super::tests::ready_service(false);
        chat.llm = Queue::new(&route());
        chat.remote = Some(10);
        let next = || -> Batch { serde_json::from_str(&requests.try_recv().unwrap().0).unwrap() };
        for key in ["a /go", "b /end", "title", "row1", "row2", "row3", "row4", "row5"] {
            chat.request(key);
        }
        assert!(chat.poll());
        let first = next();
        let mut partial: BatchResult = serde_json::from_str(&result(&first, "text", 2)).unwrap();
        partial.replies[0].status = 12;
        partial.replies[1].text = "b /стоп".into();
        replies.send(serde_json::to_string(&partial).unwrap()).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.cache["title"], "text");
        let retry = next();
        assert_eq!(retry.items, ["a /go", "b /end"]);
        assert!(first.retry.is_empty());
        assert_eq!(retry.retry.keys().copied().collect::<Vec<_>>(), [0, 1]);
        assert!(retry.dictionary.is_empty());
        replies.send(result(&retry, "Пропущено", 2)).unwrap();
        assert!(chat.poll());
        for key in &retry.items {
            assert!(chat.failed.contains(key));
            assert_eq!(chat.cache[key], *key);
        }
        assert!(requests.try_recv().is_err());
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
        assert!(chat.poll());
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
                assert_eq!(chat.cache[&key], format!("км/ч{i}"));
            }
        }
        for i in 0..8 {
            chat.request(&format!("fresh{i}"));
        }
        assert!(chat.poll());
        let fresh = next();
        assert_eq!(
            fresh.items,
            (0..8).map(|i| format!("fresh{i}")).collect::<Vec<_>>()
        );
        replies.send(result(&retry, "recovered", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.cache["row1"], "recovered1");
        let last = next();
        assert_eq!(last.items, ["row5"]);
        replies.send(result(&last, "", 12)).unwrap();
        replies.send(result(&fresh, "done", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.failed.len(), 1);
        assert!(chat.failed.contains("row5"));
        assert_eq!(chat.cache["fresh7"], "done7");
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
        assert!(chat.poll());
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        chat.request("waiting");
        let mut limited: BatchResult = serde_json::from_str(&result(&batch, "", 9)).unwrap();
        limited.replies[0] = Reply {
            status: 2,
            text: "done0".into(),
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
        assert_eq!(chat.cache["row0"], "done0");
        let queue = chat.llm.as_mut().unwrap();
        assert_eq!(queue.waiting.len(), 2);
        assert!(queue.blocked());
        queue.paused = None;
        queue.limit.lock().unwrap().resume = None;
        assert!(chat.poll());
        let retry: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        let waiting: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(retry.items, batch.items[1..]);
        assert_eq!(waiting.items, ["waiting", "during pause"]);
        replies.send(result(&waiting, "queued", 2)).unwrap();
        replies.send(result(&retry, "recovered", 2)).unwrap();
        assert!(chat.poll());
        assert_eq!(chat.cache["row7"], "recovered7");
        assert_eq!(chat.cache["waiting"], "queued");
        assert_eq!(chat.cache["during pause"], "queued");
        assert!(!chat.busy() && chat.failed.is_empty());
    }

    #[test]
    fn document_over_eight_items_is_limited_by_budget_and_live_chat_can_overtake_history() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut s, requests, replies) = super::super::tests::ready_service(false);
        let mut settings = route();
        settings.profile.tokens = 512;
        s.remote = Some(10);
        s.llm = Queue::new(&settings);
        s.selected = 1;
        for i in 0..100 {
            s.request(&format!("message{i}"));
        }
        assert!(s.poll());
        let batch = || serde_json::from_str::<Batch>(&requests.try_recv().unwrap().0).unwrap();
        let first = batch();
        assert!(first.items.len() > 8);
        let second = batch();
        assert_eq!(second.surface, 1);
        // No client snapshot here. Never substitute the preceding worker job.
        assert!(second.context.is_empty());
        assert!(requests.try_recv().is_err());
        s.fresh = true;
        s.request("message99");
        s.fresh = false;
        assert!(s.poll());
        let now = batch();
        assert_eq!(now.items, ["message99"]);
        replies.send(result(&now, "fresh", 2)).unwrap();
        assert!(s.poll());
        assert_eq!(s.cache["message99"], "fresh99");
        assert!(!s.cache.contains_key("message0"));
    }

    #[test]
    fn single_text_provider_keeps_parallel_ids_and_never_joins_fields() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let (mut s, requests, replies) = super::super::tests::ready_service(false);
        let mut settings = route();
        settings.profile.id = 16;
        s.remote = Some(16);
        s.llm = Queue::new(&settings);
        for key in ["one", "two", "one"] {
            s.request(key);
        }
        assert!(s.poll());
        let mut jobs: Vec<Batch> = requests
            .try_iter()
            .map(|r| serde_json::from_str(&r.0).unwrap())
            .collect();
        assert_eq!(jobs.len(), 2);
        for job in jobs.drain(..).rev() {
            assert_eq!(job.items.len(), 1);
            replies
                .send(result(&job, &format!("translated {}", job.items[0]), 2))
                .unwrap();
        }
        assert!(s.poll());
        assert_eq!(s.cache["one"], "translated one");
        assert_eq!(s.cache["two"], "translated two");
    }

    #[test]
    fn low_token_limits_and_long_messages_shrink_batches() {
        let mut route = route();
        route.profile.tokens = 32;
        let mut queue = Queue::new(&route).unwrap();
        for _ in 0..8 {
            queue.waiting.push_back(("Hello".to_owned(), false));
        }
        assert_eq!(queue.group().0, 1);
        queue.tokens = 256;
        assert_eq!(queue.group().0, 8);
        queue.waiting[0].0 = "a".repeat(900);
        assert_eq!(queue.group().0, 1);
    }
}
