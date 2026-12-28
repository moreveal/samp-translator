//! All incoming documents share one send window. A matched view belongs
//! to its observation across redraws, independently of the window lifetime.
use super::*;
use crate::client::{KEEP, Row};
use samp_text::Kind;

#[cfg(test)]
#[path = "echo/tests.rs"]
mod tests;

const TTL: Duration = Duration::from_secs(4);
const MAX_SENDS: usize = 32;

struct Sent {
    at: Instant,
    fragments: Vec<(String, String)>,
}

// Keep a complete translation for reordered sentences. A renderer may
// also show just one text span, without a number, tag or other separator.
// Only pair individual spans when the protected structure agrees.
fn fragments(text: &str, original: &str) -> Vec<(String, String)> {
    let mut pairs = vec![(text.to_owned(), original.to_owned())];
    let (Ok(sent), Ok(source)) = (
        Document::new(text.as_bytes(), Page::Utf8, &[]),
        Document::new(original.as_bytes(), Page::Utf8, &[]),
    ) else {
        return pairs;
    };
    let shape = |(kind, s): (Kind, &str)| (kind, kind == Kind::Text && s.trim().is_empty());
    let paired = sent.spans().map(shape).eq(source.spans().map(shape))
        && sent
            .spans()
            .filter(|(k, _)| *k != Kind::Text)
            .eq(source.spans().filter(|(k, _)| *k != Kind::Text));
    let mut authored = source.spans();
    for (kind, span) in sent.spans() {
        let counterpart = authored.next();
        let value = span.trim();
        if kind != Kind::Text || value.is_empty() || value == text {
            continue;
        }
        let display = counterpart
            .filter(|_| paired)
            .map_or(value, |(_, s)| s.trim());
        pairs.push((value.to_owned(), display.to_owned()));
    }
    pairs
}

#[derive(Default)]
pub(super) struct Receipts(VecDeque<Sent>);

impl Receipts {
    pub(super) fn expire(&mut self, now: Instant) {
        while self
            .0
            .front()
            .is_some_and(|s| now.duration_since(s.at) >= TTL)
        {
            self.0.pop_front();
        }
    }

    fn record(&mut self, text: &str, original: &str, now: Instant) {
        if [text, original].iter().any(|s| {
            s.trim().is_empty()
                || s.trim_start().starts_with('/')
                || s.chars().any(char::is_control)
        }) {
            return;
        }
        self.expire(now);
        if self.0.len() == MAX_SENDS {
            self.0.pop_front();
        }
        self.0.push_back(Sent {
            at: now,
            fragments: fragments(text, original),
        });
    }

    // Avoid parsing every unrelated UTF-8 draw while a receipt is active.
    pub(super) fn protect_bytes(
        &mut self,
        bytes: &[u8],
        page: Page,
        now: Instant,
        decode: impl FnOnce() -> Result<Document, samp_text::Error>,
    ) -> Option<Document> {
        self.expire(now);
        if self.0.is_empty() {
            return None;
        }
        if page == Page::Utf8 || bytes.is_ascii() {
            let text = std::str::from_utf8(bytes).ok()?;
            if !self
                .0
                .iter()
                .any(|sent| sent.fragments.iter().any(|(s, _)| text.contains(s)))
            {
                return None;
            }
        }
        self.protect(&decode().ok()?, now)
    }

    fn protect(&mut self, doc: &Document, now: Instant) -> Option<Document> {
        self.expire(now);
        let mut matches: Vec<_> = self
            .0
            .iter()
            .rev()
            .flat_map(|s| &s.fragments)
            .filter(|(text, _)| doc.text().contains(text))
            .collect();
        // Stable ordering gives the latest send priority on equal lengths.
        matches.sort_by_key(|(text, _)| std::cmp::Reverse(text.len()));
        doc.protect_echoes(matches.into_iter().flat_map(|(text, original)| {
            doc.text()
                .match_indices(text)
                .map(move |(start, s)| (start..start + s.len(), original.as_str()))
        }))
    }
}

/// Adapters with their own revision queues call this once when decoding
/// the source and retain the result for the lifetime of that revision.
pub(crate) fn incoming_view(doc: &Document) -> Option<Document> {
    QUEUE.lock().ok()?.receipts.protect(doc, Instant::now())
}

pub(crate) fn incoming_utf8(text: &str) -> Option<Document> {
    let bytes = text.as_bytes();
    QUEUE
        .lock()
        .ok()?
        .receipts
        .protect_bytes(bytes, Page::Utf8, Instant::now(), || {
            Document::new(bytes, Page::Utf8, &[])
        })
}

// Both strings are borrowed UTF-8. An absent original means the submitted
// field was already final (including an edited or split draft).
#[unsafe(no_mangle)]
unsafe extern "C" fn chat_sent(epoch: u32, text: *const u8, len: u32, source: *const u8, n: u32) {
    if text.is_null() || !(1..=512).contains(&len) || n > 1024 || (n != 0 && source.is_null()) {
        return;
    }
    let bytes = unsafe { std::slice::from_raw_parts(text, len as usize) };
    let raw = if n == 0 {
        bytes
    } else {
        unsafe { std::slice::from_raw_parts(source, n as usize) }
    };
    if let (Ok(sent), Ok(original)) = (std::str::from_utf8(bytes), std::str::from_utf8(raw))
        && let Ok(mut q) = QUEUE.lock()
        && epoch == outgoing_epoch()
        && q.flags != 0
    {
        q.receipts.record(sent, original, Instant::now());
    }
}

#[derive(Default)]
pub(crate) struct ChatRows(VecDeque<Option<Document>>);

impl ChatRows {
    // Return the boundary of the new suffix for scheduling. The initial
    // snapshot is history, even if it fills the whole client ring.
    pub(crate) fn update(&mut self, old: &[Row], rows: &[Row], page: Page) -> usize {
        if old == rows {
            return rows.len();
        }
        // The native array shifts toward slot zero as new rows arrive.
        // Compare whole observations, ignoring only the moving slot.
        let retained = (1..=old.len().min(rows.len()))
            .rev()
            .find(|&n| {
                old[old.len() - n..].iter().zip(rows).all(|(a, b)| {
                    a.stamp == b.stamp
                        && a.body == b.body
                        && a.prefix == b.prefix
                        && a.color == b.color
                        && a.prefix_color == b.prefix_color
                })
            })
            .unwrap_or(0);
        self.0.drain(..self.0.len().saturating_sub(retained));
        self.0.resize_with(retained, || None);
        let Ok(mut q) = QUEUE.lock() else { return rows.len() };
        let now = Instant::now();
        for row in &rows[retained..] {
            let view = q
                .receipts
                .protect_bytes(&row.body, page, now, || Document::new(&row.body, page, &[]));
            self.0.push_back(view);
        }
        if old.is_empty() { rows.len() } else { retained }
    }

    pub(crate) fn get(&self, index: usize) -> Option<&Document> {
        self.0.get(index)?.as_ref()
    }
}

// Keep protected answers on the observed object, outside the shared
// text cache. Temporary buffers also need a freshness limit.
pub(super) struct Seen {
    pub(super) kind: Surface,
    owner: usize,
    raw: Vec<u8>,
    last: Instant,
    pub(super) view: Option<Arc<Document>>,
    pub(super) answer: Option<Ready>,
}

impl Queue {
    pub(super) fn present_owned(
        &mut self,
        kind: Surface,
        owner: usize,
        bytes: &[u8],
        base: u32,
        now: Instant,
    ) -> Option<String> {
        if self.flags & kind.settings_bit() == 0 {
            return None;
        }
        let existing = self
            .seen
            .iter()
            .position(|row| row.kind == kind && row.owner == owner);
        let index = if let Some(i) = existing
            && self.seen[i].raw == bytes
            && (kind == Surface::Chat
                || now.duration_since(self.seen[i].last) < Duration::from_millis(750))
        {
            self.seen[i].last = now;
            i
        } else {
            if let Some(i) = existing {
                self.forget_view(i);
            }
            let page = crate::view::PAGES.get(self.page as usize)?.0;
            let view = self
                .receipts
                .protect_bytes(bytes, kind.encoding(page), now, || {
                    kind.document(bytes, page)
                })
                .map(Arc::new);
            // Remember existing chat rows even before a send so scrolling
            // through history cannot change their display.
            if view.is_none() && kind != Surface::Chat {
                return self.cached_presentation(kind, bytes, base);
            }
            if self.seen.len() == 2 * KEEP {
                self.forget_view(0);
            }
            self.seen.push_back(Seen {
                kind,
                owner,
                raw: bytes.into(),
                last: now,
                view,
                answer: None,
            });
            self.seen.len() - 1
        };
        let row = &self.seen[index];
        let Some(view) = row.view.clone() else {
            return self.cached_presentation(kind, bytes, base);
        };
        match &row.answer {
            Some(Ready::Text(value)) => return Some(value.clone()),
            Some(Ready::Styled(value)) => {
                return value.tagged(base).or_else(|| Some(view.text().into()));
            }
            Some(Ready::RetryAt(deadline)) if *deadline > now => {}
            _ => self.enqueue(kind, bytes, now, Some(view.clone())),
        }
        Some(view.text().into())
    }

    fn forget_view(&mut self, i: usize) {
        if let Some(view) = self.seen.remove(i).and_then(|row| row.view) {
            self.pending
                .retain(|job| !job.view.as_ref().is_some_and(|v| Arc::ptr_eq(v, &view)));
        }
    }
}
