//! Visible text has priority over incremental R3-1 label snapshots.
//! No player objects, renderer pointers or dialog input buffers are retained.
use crate::pipeline::{Output, render};
use crate::service::Service;
#[path = "labels.rs"]
pub(crate) mod labels;
use samp_text::{Document, Page};
use std::sync::atomic::{AtomicU32, Ordering};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
enum Surface {
    Chat = 1,
    Dialog = 2,
    Bubble = 4,
    Label = 8,
    Utf8Bubble,
    Utf8Label,
}

impl Surface {
    fn settings_bit(self) -> u8 {
        match self {
            Self::Utf8Bubble => Self::Bubble as u8,
            Self::Utf8Label => Self::Label as u8,
            _ => self as u8,
        }
    }

    fn document(self, raw: &[u8], server: Page) -> Result<Document, samp_text::Error> {
        if matches!(self, Self::Chat | Self::Utf8Bubble | Self::Utf8Label) {
            // The font bridge can display supplementary symbols and private-use glyphs.
            return Document::renderer_utf8(raw, |c| {
                matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{f0000}'..='\u{10fffd}')
                    || (c > '\u{ffff}' && !c.is_alphanumeric())
            });
        }
        Document::new(raw, self.encoding(server), &[])
    }

    fn encoding(self, server: Page) -> Page {
        match self {
            Self::Chat | Self::Utf8Bubble | Self::Utf8Label => Page::Utf8,
            _ => server,
        }
    }

    // Feature bits do not define scheduling order. A long visible history
    // must not evict an active dialog from the foreground queue.
    fn priority(self) -> u8 {
        match self {
            Self::Dialog => 0,
            Self::Bubble | Self::Utf8Bubble => 1,
            Self::Chat => 2,
            Self::Label | Self::Utf8Label => 3,
        }
    }
}

// Clearing the editor must never wait for the worker queue.
static DRAFT: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
extern "C" fn draft_revision() -> u32 {
    DRAFT.load(Ordering::Acquire)
}
#[unsafe(no_mangle)]
extern "C" fn cancel_draft() {
    DRAFT.fetch_add(1, Ordering::AcqRel);
}

static DISPLAY_EPOCH: AtomicU32 = AtomicU32::new(1);
static CEF_EPOCH: AtomicU32 = AtomicU32::new(1);
pub(crate) fn display_epoch() -> u32 { DISPLAY_EPOCH.load(Ordering::Acquire) }
pub(crate) fn cef_epoch() -> u32 { CEF_EPOCH.load(Ordering::Acquire) }
static EPOCH: AtomicU32 = AtomicU32::new(1);
pub(crate) fn translation_epoch() -> u32 {
    EPOCH.load(Ordering::Acquire)
}

// The native translation_epoch ABI is used by the editor and outgoing RPCs.
// Incoming renderers use the Rust accessor above.
static OUTGOING_EPOCH: AtomicU32 = AtomicU32::new(1);
#[unsafe(export_name = "translation_epoch")]
extern "C" fn outgoing_epoch() -> u32 {
    OUTGOING_EPOCH.load(Ordering::Acquire)
}

enum Ready {
    Text(String),
    Styled(Output),
    RetryAt(Instant),
}

#[derive(Default)]
struct Queue {
    flags: u32,
    labels: labels::Labels,
    page: u32,
    revision: u32,
    ready: HashMap<Surface, HashMap<Arc<[u8]>, Ready>>,
    pending: VecDeque<Job>,
    foreground_due: bool,
    ready_order: VecDeque<(Surface, Arc<[u8]>)>,
    outgoing: Option<String>,
    outgoing_path:u8,
    local_preview: bool,
    reply: Option<String>,
    preview: Option<String>,
}
#[derive(Clone)]
struct Job {
    raw: Arc<[u8]>,
    kind: Surface,
    seen: Instant,
    born: Instant,
    promoted: bool,
}
// Keep the allocation alive until publication. Equal bytes can belong to
// a later subscription after eviction, expiry or reuse of a label slot.
#[derive(Clone)]
struct Work {
    raw: Arc<[u8]>,
    kind: Surface,
    epoch: u32,
    pooled: bool,
}
impl Queue {
    fn front_work(&self) -> Option<Work> {
        let job = self.pending.front()?;
        let pool = (job.kind == Surface::Label).then(|| self.labels.ticket(&job.raw)).flatten();
        Some(Work {
            pooled: pool.is_some(),
            raw: pool.unwrap_or_else(|| job.raw.clone()),
            kind: job.kind,
            epoch: translation_epoch(),
        })
    }

    fn deliver(&mut self, work: Work, ready: Ready) -> bool {
        if work.epoch != translation_epoch() {
            return false;
        }
        let Work { kind, raw, pooled, .. } = work;
        if pooled {
            if self.labels.complete(&raw, Some(&raw), ready).is_ok() {
                self.finish(kind, &raw);
                return true;
            }
            return false;
        }
        if !self.pending.iter().any(|j| j.kind == kind && Arc::ptr_eq(&j.raw, &raw)) {
            return false;
        }
        // A visible label can acquire a pool subscription during inference.
        if kind == Surface::Label && self.labels.ticket(&raw).is_some() {
            let _ = self.labels.complete(&raw, None, ready);
            self.finish(kind, &raw);
        } else {
            self.complete(kind, raw, ready);
        }
        true
    }

    fn observe(&mut self, kind: Surface, raw: &[u8], now: Instant) {
        if let Some(job) = self
            .pending
            .iter_mut()
            .find(|j| j.kind == kind && j.raw.as_ref() == raw)
        {
            if now.saturating_duration_since(job.seen) < Duration::from_millis(750) {
                job.seen = now;
                return;
            }
            self.pending
                .retain(|j| now.saturating_duration_since(j.seen) < Duration::from_millis(750));
        }
        // Expired jobs must not reject the first draw of a new window.
        if self.pending.len() >= 32 {
            self.pending
                .retain(|j| now.saturating_duration_since(j.seen) < Duration::from_millis(750));
        }
        if self.pending.len() >= 32 {
            // A slow worker can age the entire queue. Still admit a new window
            // or speaker by evicting the newest lowest-priority request.
            let urgent = matches!(kind, Surface::Dialog | Surface::Bubble | Surface::Utf8Bubble);
            let Some((i, _)) = self.pending.iter().enumerate()
                .filter(|(_, j)| {
                    j.kind.priority() > kind.priority()
                        && (urgent || now.saturating_duration_since(j.born) < Duration::from_secs(2))
                })
                .max_by_key(|(_, j)| (j.kind.priority(), j.born))
            else {
                return;
            };
            self.pending.remove(i);
        }
        let i = self
            .pending
            .iter()
            .position(|j| {
                j.kind.priority() > kind.priority()
                    && now.saturating_duration_since(j.born) < Duration::from_secs(2)
            })
            .unwrap_or(self.pending.len());
        self.pending.insert(
            i,
            Job {
                raw: Arc::from(raw),
                kind,
                seen: now,
                born: now,
                promoted: false,
            },
        );
    }
    fn next(&mut self, now: Instant) -> Option<Arc<[u8]>> {
        self.pending
            .retain(|j| now.duration_since(j.seen) < Duration::from_millis(750));
        // Alternate aged work and normal priority on completion, never on a
        // poll. An in-flight job can span hundreds of draws.
        let next = self.pending.iter().enumerate().min_by_key(|(_, job)| {
            if !self.foreground_due
                && now.saturating_duration_since(job.born) >= Duration::from_secs(2)
            {
                (0, job.born)
            } else {
                (1 + job.kind.priority(), job.born)
            }
        });
        if let Some((i, _)) = next
            && i != 0
            && let Some(job) = self.pending.remove(i)
        {
            self.pending.push_front(job);
        }
        let job = self.pending.front_mut()?;
        job.promoted = !self.foreground_due
            && now.saturating_duration_since(job.born) >= Duration::from_secs(2);
        Some(job.raw.clone())
    }
    fn sample(&mut self, id: usize, raw: Option<&[u8]>) {
        if let Some(old) = self.labels.update(id, raw) {
            self.pending
                .retain(|j| j.kind != Surface::Label || j.raw.as_ref() != old.as_ref());
        }
        // Visible text may have finished before the first incremental sweep.
        if let Some(key) = raw
            && let Some(value) = self
                .ready
                .get_mut(&Surface::Label)
                .and_then(|c| c.remove(key))
        {
            self.ready_order
                .retain(|(kind, v)| *kind != Surface::Label || v.as_ref() != key);
            let _ = self.labels.complete(key, None, value);
        }
    }
    fn result(&self, kind: Surface, raw: &[u8]) -> Option<&Ready> {
        if kind == Surface::Label
            && let Some(v) = self.labels.get(raw)
        {
            return Some(v);
        }
        self.ready.get(&kind)?.get(raw)
    }
    fn presentation(&mut self, kind: Surface, bytes: &[u8], base: u32) -> Option<String> {
        if self.flags & u32::from(kind.settings_bit()) == 0 {
            return None;
        }
        match self.result(kind, bytes) {
            Some(Ready::Text(value)) => return Some(value.clone()),
            Some(Ready::Styled(value)) => return value.tagged(base),
            Some(Ready::RetryAt(deadline)) if Instant::now() < *deadline => return None,
            _ => {}
        }
        if kind == Surface::Label
            && let Some(&(page, _)) = crate::view::PAGES.get(self.page as usize)
            && let Some(result) = labels::replay(page, bytes)
            && let Some(text) = result.tagged(base).filter(|s| s.len() < 8192)
        {
            // Install the exact current revision before the pool or the
            // visible queue can submit it to the worker a second time.
            if self.labels.ticket(bytes).is_some() {
                let _ = self.labels.complete(bytes, None, Ready::Styled(result));
                self.finish(kind, bytes);
            } else {
                self.complete(kind, bytes, Ready::Styled(result));
            }
            return Some(text);
        }
        self.observe(kind, bytes, Instant::now());
        None
    }
    fn finish(&mut self, kind: Surface, raw: &[u8]) {
        if let Some(i) = self.pending.iter().position(|j| j.kind == kind && j.raw.as_ref() == raw)
            && let Some(job) = self.pending.remove(i)
            && i == 0
        {
            self.foreground_due = job.promoted;
        }
    }
    fn complete(&mut self, kind: Surface, raw: impl Into<Arc<[u8]>>, value: Ready) {
        let raw = raw.into();
        self.finish(kind, &raw);
        // A retry replaces a previous deadline without duplicating FIFO keys.
        if let Some(slot) = self.ready.get_mut(&kind).and_then(|c| c.get_mut(&raw)) {
            *slot = value;
            return;
        }
        if self.ready_order.len() >= 256
            && let Some((source, old)) = self.ready_order.pop_front()
            && let Some(cache) = self.ready.get_mut(&source)
        {
            cache.remove(&old);
        }
        self.ready_order.push_back((kind, raw.clone()));
        self.ready.entry(kind).or_default().insert(raw, value);
    }
}
static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Default::default);

#[unsafe(no_mangle)]
unsafe extern "C" fn label_view(view: *const [f32; 16], projection: *const [f32; 16]) {
    // Both matrices are copied synchronously from the current D3D9 pass.
    let eye = unsafe { view.as_ref().zip(projection.as_ref()) }
        .and_then(|(v, p)| labels::camera(v, p));
    if let Ok(mut q) = QUEUE.try_lock() {
        q.labels.eye = eye.map(|position| (position, Instant::now()));
    }
}

#[unsafe(no_mangle)]
extern "C" fn sample_labels(pool: usize) {
    use crate::client::{BATCH, label_slice};
    let (cursor, epoch) = {
        let Ok(q) = QUEUE.try_lock() else { return };
        if q.flags & Surface::Label as u32 == 0 {
            return;
        }
        (q.labels.cursor(), translation_epoch())
    };
    let mut batch = Vec::with_capacity(BATCH);
    let _ = label_slice(pool, cursor, |id, raw, position| batch.push((id, raw, position)));
    if let Ok(mut q) = QUEUE.try_lock()
        && epoch == translation_epoch()
    {
        for (id, raw, position) in batch {
            q.sample(id, raw.as_deref());
            q.labels.rank(id, position);
        }
        q.labels.advance(BATCH);
    }
}

pub fn configure(flags: u32, page: u32) {
    if let Ok(mut q) = QUEUE.lock() {
        EPOCH.fetch_add(1, Ordering::AcqRel);
        DISPLAY_EPOCH.fetch_add(1, Ordering::AcqRel);
        CEF_EPOCH.fetch_add(1, Ordering::AcqRel);
        OUTGOING_EPOCH.fetch_add(1, Ordering::AcqRel);
        labels::clear_replay();
        *q = Queue {
            flags,
            page,
            ..Default::default()
        };
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn surface_text(
    page: u32,
    kind: i32,
    raw: *const u8,
    len: u32,
    out: *mut u8,
    cap: u32,
    base: u32,
) -> u32 {
    if raw.is_null() || out.is_null() || len == 0 || len > 4096 {
        return 0;
    }
    let Some((codec, local)) = crate::view::PAGES
        .get(page as usize)
        .map(|p| (p.0, local_page()))
    else {
        return 0;
    };
    let bytes = unsafe { std::slice::from_raw_parts(raw, len as usize) };
    // DXUT measures the final UTF-8 string before replacing a native call.
    let panel = kind == 0x102;
    let kind = match kind {
        2 | 0x102 => Surface::Dialog,
        4 => Surface::Bubble,
        8 => Surface::Label,
        _ => return 0,
    };
    let translated = match QUEUE.try_lock() {
        Ok(mut q) if q.page == page => q.presentation(kind, bytes, base),
        // A transient queue lock must not flash the original for a warm timer.
        Err(_) if kind == Surface::Label => labels::replay(codec, bytes).and_then(|v| v.tagged(base)),
        _ => None,
    };
    if translated.is_none() && (Some(codec) == local || bytes.is_ascii()) {
        return 0;
    }
    let Some(text) = translated.or_else(|| codec.decode(bytes).ok()) else {
        return 0;
    };
    if panel {
        return unsafe { write_display(text.as_bytes(), out, cap) };
    }
    let (data, wide) = if let Some(v) = local
        .filter(|_| !text.contains('\t'))
        .and_then(|p| p.encode_display(&text, cap.saturating_sub(1) as usize).ok())
    {
        (v, 0)
    } else {
        (text.into_bytes(), 1 << 31)
    };
    let len = unsafe { write_display(&data, out, cap) };
    if len == 0 { 0 } else { wide | len }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn world_text_utf8(
    kind: u32, text: *const u8, len: u32, out: *mut u8, cap: u32, color: u32,
) -> u32 {
    if text.is_null() || out.is_null() || !(1..=4096).contains(&len) {
        return 0;
    }
    let kind = match kind {
        4 => Surface::Utf8Bubble,
        8 => Surface::Utf8Label,
        _ => return 0,
    };
    let bytes = unsafe { std::slice::from_raw_parts(text, len as usize) };
    let Ok(source) = std::str::from_utf8(bytes) else { return 0 };
    let Ok(mut q) = QUEUE.try_lock() else { return 0 };
    let Some(result) = q.presentation(kind, bytes, color) else { return 0 };
    if result == source || result.contains(['\n', '\r', '\t']) { return 0; }
    unsafe { write_display(result.as_bytes(), out, cap) }
}

unsafe fn write_display(data: &[u8], out: *mut u8, cap: u32) -> u32 {
    if data.is_empty() || data.len() >= cap as usize || data.contains(&0) {
        return 0;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), out, data.len());
        *out.add(data.len()) = 0;
    }
    data.len() as u32
}

/// Request one incoming chat body before the host measures it. Both input
/// and tagged output use UTF-8 regardless of the connection's code page.
/// Returns the byte length excluding NUL, or zero with the buffer untouched
/// while unavailable. The host retains the original and may poll on redraw.
///
/// # Safety
/// The caller supplies a readable input of len bytes and a writable output
/// of cap bytes for this call only. Neither pointer is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn chat_presentation(
    raw: *const u8,
    len: u32,
    out: *mut u8,
    cap: u32,
    base: u32,
) -> u32 {
    if raw.is_null() || out.is_null() || !(1..=4096).contains(&len) || cap < 2 {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(raw, len as usize) };
    if bytes.contains(&0) || std::str::from_utf8(bytes).is_err() {
        return 0;
    }
    let Some(value) = QUEUE
        .try_lock()
        .ok()
        .and_then(|mut q| q.presentation(Surface::Chat, bytes, base))
    else {
        return 0;
    };
    unsafe { write_display(value.as_bytes(), out, cap) }
}

fn local_page() -> Option<Page> {
    match unsafe { windows_sys::Win32::Globalization::GetACP() } {
        1250 => Some(Page::Cp1250),
        1251 => Some(Page::Cp1251),
        1252 => Some(Page::Cp1252),
        949 => Some(Page::Cp949),
        65001 => Some(Page::Utf8),
        _ => None,
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn outgoing_route(text:*const u8,n:u32,dialog:bool)->bool{
 unsafe { enqueue_outgoing(text, n, dialog, false) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn outgoing_preview(text: *const u8, n: u32, dialog: bool) -> bool {
    unsafe { enqueue_outgoing(text, n, dialog, true) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn outgoing(text:*const u8,n:u32)->bool{
 unsafe { enqueue_outgoing(text, n, false, false) }
}
unsafe fn enqueue_outgoing(text: *const u8, n: u32, dialog: bool, local_preview: bool) -> bool {
    if text.is_null() || n == 0 || n > 1024 {
        return false;
    }
    let Ok(value) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(text, n as usize) })
    else {
        return false;
    };
    if value.trim().is_empty()
        || value.trim_start().starts_with('/')
        || value.chars().any(char::is_control)
    {
        return false;
    }
    let Ok(mut q) = QUEUE.try_lock() else {
        return false;
    };
    q.revision = DRAFT.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    q.outgoing_path = if dialog { 128 } else { 64 };
    q.local_preview = local_preview;
    q.outgoing = Some(value.to_string());
    q.reply = None;
    q.preview = None;
    true
}
#[unsafe(no_mangle)]
unsafe extern "C" fn outgoing_result(out: *mut u8, cap: u32) -> i32 {
    let Ok(q) = QUEUE.try_lock() else {
        return 0;
    };
    if q.revision != DRAFT.load(Ordering::Acquire) {
        return 0;
    }
    let Some(reply) = q.reply.as_ref().or(q.preview.as_ref()) else {
        return 0;
    };
    if reply.is_empty() || out.is_null() || reply.len() >= cap as usize {
        return -1;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(reply.as_ptr(), out, reply.len());
        *out.add(reply.len()) = 0;
    }
    if q.reply.is_some() { 1 } else { 2 }
}
pub struct Reverse {
    service: Service,
    last: Instant,
}
#[cfg(test)]
pub fn invalidate_translations() {
    invalidate_routes(crate::online::Changes(255));
}

pub fn update_flags(flags: u32) {
    if let Ok(mut q) = QUEUE.lock() {
        let disabled = q.flags & !flags;
        q.flags = flags;
        q.pending.retain(|job| disabled & u32::from(job.kind.settings_bit()) == 0);
        if disabled & (u32::from(q.outgoing_path) << 2) != 0 {
            OUTGOING_EPOCH.fetch_add(1, Ordering::AcqRel);
            q.outgoing = None;
            q.reply = None;
            q.preview = None;
        }
    }
}

pub fn invalidate_routes(routes: crate::online::Changes) {
    let mask = routes.0;
    if mask == 0 { return; }
    if let Ok(mut q) = QUEUE.lock() {
        if routes.outgoing() && (q.outgoing_path == 0 || q.outgoing_path & mask != 0) {
            OUTGOING_EPOCH.fetch_add(1, Ordering::AcqRel);
            q.outgoing = None;
            q.reply = None;
            q.preview = None;
        }
        if mask & 8 != 0 {
            EPOCH.fetch_add(1, Ordering::AcqRel);
            labels::clear_replay();
            q.labels = Default::default();
        }
        if mask & 16 != 0 { DISPLAY_EPOCH.fetch_add(1, Ordering::AcqRel); }
        if mask & 32 != 0 { CEF_EPOCH.fetch_add(1, Ordering::AcqRel); }
        if mask & 15 != 0 {
            q.ready.retain(|kind, _| kind.settings_bit() & mask == 0);
            q.ready_order.retain(|(kind, _)| kind.settings_bit() & mask == 0);
            q.pending.retain(|job| job.kind.settings_bit() & mask == 0);
        }
    }
}
impl Reverse {
    pub fn inner(&mut self) -> &mut Service {
        &mut self.service
    }
    pub fn shared(service: Service) -> Self {
        Self {
            service,
            last: Instant::now(),
        }
    }
    pub fn status(&self) -> i32 {
        self.service.status()
    }
    pub fn start(root: &Path, mode: usize, beam_search: bool) -> Option<Self> {
        let route = crate::view::MODES.get(mode)?.1;
        if route.is_empty() {
            return None;
        }
        Service::launch(root.into(), route, beam_search).map(|service| Self {
            service,
            last: Instant::now(),
        })
    }
}
pub fn tick(
    page: Page,
    mode: usize,
    svc: Option<&mut Service>,
    root: &Path,
    reverse: &mut Option<Reverse>,
    router: &mut crate::language::Router,
) {
    if svc.is_none() && reverse.is_none() {
        if let Ok(mut q) = QUEUE.try_lock()
            && q.outgoing.take().is_some()
        {
            q.reply = Some(String::new());
        }
        return;
    }
    if reverse.as_ref().is_some_and(|r| {
        !crate::online::outgoing_enabled() && r.service.remote.is_none()
            && !r.service.shared && r.service.ready && r.last.elapsed() > Duration::from_secs(30)
    }) {
        *reverse = None;
    }
    let (draft, task, revision, epoch, draft_epoch, path, local_preview) = {
        let Ok(mut q) = QUEUE.lock() else {
            return;
        };
        let now = Instant::now();
        if q.revision != DRAFT.load(Ordering::Acquire) {
            q.outgoing = None;
            q.reply = None;
            q.preview = None;
        }
        let task = svc.as_ref().and_then(|_| q.next(now)).and_then(|_| {
            let job = q.pending.front()?;
            if job.kind == Surface::Label
                && now.saturating_duration_since(job.born) < Duration::from_secs(2)
            {
                return None;
            }
            q.front_work()
        });
        (q.outgoing.clone(), task, q.revision, translation_epoch(), outgoing_epoch(), q.outgoing_path, q.local_preview)
    };
    if draft.is_none() && reverse.as_mut().is_some_and(|r| !r.service.poll()) {
        *reverse = None;
    }
    if let Some(value) = draft {
        let mut partial = String::new();
        let answer = (|| {
            if reverse.is_none() && let Some(svc) = svc.as_deref()
                && !svc.shared && !crate::online::outgoing_enabled()
            {
                *reverse = Reverse::start(root, mode, svc.beam_search);
            }
            let Some(rev) = reverse.as_mut() else {
                return Some(String::new());
            };
            rev.last = Instant::now();
            if !rev.service.poll() {
                *reverse = None;
                return Some(String::new());
            }
            let doc = Document::new(value.as_bytes(), Page::Utf8, &[]).ok()?;
            let output = if local_preview {
                crate::pipeline::local_draft(&doc, &mut rev.service, path)
            } else {
                render(&doc, &mut rev.service, path, true)
            };
            let result = match output {
                Output::Pending => return None,
                Output::Preview(v) => {
                    partial = v;
                    return None;
                }
                Output::Failed => return Some(String::new()),
                final_value => final_value.tagged(0xffffff)?,
            };
            Some(if page.encode_chat(&result, 1024).is_ok() {
                result
            } else {
                String::new()
            })
        })();
        if answer.is_none()
            && !partial.trim().is_empty()
            && let Ok(mut q) = QUEUE.lock()
            && draft_epoch == outgoing_epoch()
            && revision == q.revision
            && revision == DRAFT.load(Ordering::Acquire)
            && q.outgoing.as_ref() == Some(&value)
        {
            q.preview = Some(partial);
        }
        if let Some(result) = answer
            && let Ok(mut q) = QUEUE.lock()
            && draft_epoch == outgoing_epoch()
            && revision == q.revision
            && revision == DRAFT.load(Ordering::Acquire)
            && q.outgoing.as_ref() == Some(&value)
        {
            q.reply = Some(result);
            q.outgoing = None;
        }
    }
    if let (Some(task), Some(svc)) = (task, svc) {
        let surface = task.kind;
        if matches!(surface, Surface::Chat | Surface::Bubble | Surface::Utf8Bubble)
            && let Ok(doc) = surface.document(&task.raw, page)
        {
            use crate::language::Route;
            let output = match router.route_for(root, mode, &doc, svc) {
                Route::Translate(worker) => render(&doc, worker, surface.settings_bit(), false),
                Route::Original => Output::Failed,
                Route::RetryAt(deadline) => {
                    if let Ok(mut q) = QUEUE.lock()
                        && epoch == translation_epoch()
                    {
                        q.deliver(task, Ready::RetryAt(deadline));
                    }
                    return;
                }
            };
            publish(output, task);
        } else {
            run_surface(page, svc, task)
        }
    }
}
pub fn labels_tick(page: Page, svc: Option<&mut Service>) {
    let Some(svc) = svc else { return };
    // The global scheduler already reserves time for labels. Within this
    // lane, keep the incremental pool moving even with constant visible work.
    background(page, svc, true);
    // This loop runs on the worker thread. A 16–32 ms sleep per cache hit
    // would leave thirty simultaneous clocks out of date for up to a second.
    // Only the first item may start inference. Stop at a miss or urgent work.
    let start = Instant::now();
    for index in 0..8 {
        let task = QUEUE.lock().ok().and_then(|q| {
            q.pending.front().filter(|j| j.kind == Surface::Label
                && j.seen.elapsed() < Duration::from_millis(750))?;
            q.front_work()
        });
        let Some(task) = task else {
            if index == 0 {
                background(page, svc, false);
            }
            break;
        };
        if index == 0 {
            run_surface(page, svc, task);
        } else {
            let Ok(doc) = Document::new(&task.raw, page, &[]) else { break };
            if !render_label(&doc, &mut Cached(svc), task) {
                break;
            }
        }
        if !svc.available() || start.elapsed() >= Duration::from_micros(250) {
            break;
        }
    }
}

struct Cached<'a>(&'a Service);
impl crate::pipeline::Engine for Cached<'_> {
    fn query(&mut self, key: &str, _: bool) -> crate::pipeline::Answer<'_> {
        use crate::pipeline::Answer;
        if self.0.failed.contains(key) {
            return if key.starts_with(crate::alignment::ALIGNED) {
                Answer::Failed
            } else {
                Answer::Pending
            };
        }
        self.0.cache.get(key).map_or(Answer::Pending, |v| Answer::Final(v))
    }

    fn alignment(&self) -> crate::pipeline::Alignment {
        crate::pipeline::Engine::alignment(self.0)
    }
}
fn background(page: Page, svc: &mut Service, reserved: bool) {
    if !svc.available() {
        return;
    }
    let Some((key, epoch)) = QUEUE.lock().ok().and_then(|mut q| {
        q.labels
            .next(reserved)
            .map(|key| (key, translation_epoch()))
    }) else {
        return;
    };
    run_surface(page, svc, Work { raw: key, kind: Surface::Label, epoch, pooled: true });
}
fn run_surface(page: Page, svc: &mut Service, task: Work) {
    let result = match task.kind.document(&task.raw, page) {
        Ok(doc) if task.kind == Surface::Label => {
            render_label(&doc, svc, task);
            return;
        }
        Ok(doc) => render(&doc, svc, task.kind.settings_bit(), false),
        Err(_) => Output::Failed,
    };
    publish(result, task);
}
fn render_label(doc: &Document, engine: &mut impl crate::pipeline::Engine, task: Work) -> bool {
    if doc.raw().len() > labels::MAX_DYNAMIC || !doc.spans().any(|(kind, _)| kind == samp_text::Kind::Number) {
        return publish(render(doc, engine, Surface::Label as u8, false), task);
    }
    let mut capture = labels::Capture::new(engine);
    let result = render(doc, &mut capture, Surface::Label as u8, false);
    let epoch = task.epoch;
    if publish(result, task) {
        capture.commit(epoch, doc.page());
        return true;
    }
    false
}
fn publish(result: Output, task: Work) -> bool {
    if matches!(result, Output::Pending | Output::Preview(_)) {
        return false;
    }
    let ready = match result.tagged(0).filter(|v| v.len() < 8192) {
        None => Ready::Styled(Output::Failed),
        Some(_) if result.needs_base() => Ready::Styled(result),
        Some(text) => Ready::Text(text),
    };
    let valid = !matches!(ready, Ready::Styled(Output::Failed));
    QUEUE.lock().is_ok_and(|mut q| q.deliver(task, ready) && valid)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn decode_reply(page: u32, raw: *const u8, len: u32, out: *mut u8) -> u32 {
    let Some(&(codec, _)) = crate::view::PAGES.get(page as usize) else {
        return 0;
    };
    if raw.is_null() || out.is_null() || !(1..=128).contains(&len) {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(raw, len as usize) };
    let Ok(value) = codec.decode(bytes) else { return 0 };
    if value.len() > 512 || codec.encode_chat(&value, 128).as_deref().ok() != Some(bytes) {
        return 0;
    }
    unsafe { std::ptr::copy_nonoverlapping(value.as_ptr(), out, value.len()) };
    value.len() as u32
}

/// One native submit consumes only the first part. The rest stays editable.
#[unsafe(no_mangle)]
unsafe extern "C" fn encode_draft(
    page: u32,
    raw: *const u8,
    len: u32,
    bytes: *mut u8,
    rest: *mut u8,
    dialog: bool,
    display: *mut u8,
) -> i32 {
    if raw.is_null() || bytes.is_null() || rest.is_null() || len == 0 || len > 4095 {
        return -1;
    }
    let Some(&(page, _)) = crate::view::PAGES.get(page as usize) else {
        return -1;
    };
    let Ok(value) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(raw, len as usize) })
    else {
        return -1;
    };
    let Ok(parts) = samp_text::chat_parts(page, value, 128) else {
        return -1;
    };
    let Some(first) = parts.first() else {
        return -1;
    };
    if dialog && parts.len() > 1 {
        return -2;
    }
    let Ok(encoded) = page.encode_chat(first, 128) else {
        return -1;
    };
    let tail = parts[1..].join(" ");
    if tail.len() >= 4096 {
        return -1;
    }
    unsafe {
        if !display.is_null() {
            if first.len() > 512 {
                return -1;
            }
            std::ptr::copy_nonoverlapping(first.as_ptr(), display, first.len());
            *display.add(first.len()) = 0;
        }
        std::ptr::copy_nonoverlapping(encoded.as_ptr(), bytes, encoded.len());
        *bytes.add(encoded.len()) = 0;
        std::ptr::copy_nonoverlapping(tail.as_ptr(), rest, tail.len());
        *rest.add(tail.len()) = 0;
    }
    encoded.len() as i32
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) static FIXTURE: Mutex<()> = Mutex::new(());
    fn host(input: &[u8], out: &mut [u8], base: u32) -> usize {
        unsafe {
            chat_presentation(
                input.as_ptr(),
                input.len() as u32,
                out.as_mut_ptr(),
                out.len() as u32,
                base,
            ) as usize
        }
    }

    #[test]
    fn renderer_price_glyph_survives_with_a_legacy_server_code_page() {
        use crate::pipeline::{Answer, Engine};
        struct Translate;
        impl Engine for Translate {
            fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
                assert_eq!(text, "Стоимость:");
                Answer::Final("Cost:")
            }
        }
        let source = "\u{f23b} Стоимость: {90EE90}{90EE90}\u{1fc22}1.000";
        assert!(Page::Cp1251.encode_display(source, 4096).is_err());
        for kind in [Surface::Chat, Surface::Utf8Label, Surface::Utf8Bubble] {
            let doc = kind.document(source.as_bytes(), Page::Cp1251).unwrap();
            let shown = render(&doc, &mut Translate, kind.settings_bit(), false)
                .tagged(0xffffff).unwrap();
            assert_eq!(shown, "\u{f23b} Cost: {90EE90}{90EE90}\u{1fc22}1.000");
        }
    }

    #[test]
    fn host_chat_contract() {
        use crate::pipeline::Part;
        use samp_text::Kind;
        let _lock = FIXTURE.lock().unwrap();
        let body = "안녕하세요".as_bytes();
        let mut buf = [0xac; 128];
        configure(2, 0);
        assert_eq!(host(body, &mut buf, 0), 0);
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        configure(1, 0);
        for bad in [b"".as_slice(), b"\xff", b"word\0other", &[b'x'; 4097]] {
            assert_eq!(host(bad, &mut buf, 0), 0);
        }
        assert_eq!(host(body, &mut buf[..1], 0), 0);
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        for _ in 0..3 {
            assert_eq!(host(body, &mut buf, 0), 0);
        }
        {
            let mut queue = QUEUE.lock().unwrap();
            assert_eq!(queue.pending.len(), 1);
            assert_eq!(queue.pending[0].kind, Surface::Chat);
            assert_eq!(host(body, &mut buf, 0), 0); // render callback must not wait
            queue.observe(Surface::Dialog, body, Instant::now());
            assert_eq!(queue.pending.front().unwrap().kind, Surface::Dialog);
            queue.complete(
                Surface::Dialog,
                body.to_vec(),
                Ready::Text("different".into()),
            );
        }
        assert_eq!(host(body, &mut buf, 0), 0);
        let value = || {
            Output::Final(vec![
                Part {
                    kind: Kind::Text,
                    color: Some(0xff0000),
                    text: "Добрый".into(),
                },
                Part {
                    kind: Kind::Text,
                    color: None,
                    text: " день".into(),
                },
            ])
        };
        let work = QUEUE.lock().unwrap().front_work().unwrap();
        publish(value(), work.clone());
        let expected = "{FF0000}Добрый{123456} день";
        assert_eq!(host(body, &mut buf[..expected.len()], 0x123456), 0);
        assert_eq!(buf, [0xac; 128]);
        let n = host(body, &mut buf[..expected.len() + 1], 0xdd123456);
        assert_eq!(&buf[..n], expected.as_bytes());
        assert_eq!(buf[n], 0);
        assert_eq!(buf[n + 1], 0xac);
        let n = host(body, &mut buf, 0x987654);
        assert_eq!(&buf[..n], "{FF0000}Добрый{987654} день".as_bytes());
        invalidate_translations();
        publish(value(), work);
        assert_eq!(host(body, &mut buf, 0), 0);
        configure(0, 0);
    }

    #[test]
    #[ignore = "requires installed offline ru-en and ru-ko CPU models"]
    fn host_chat_utf8_on_legacy_connection() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut buf = [0; 512];
        let body = "Где можно арендовать машину?".as_bytes();
        let mut results = Vec::new();
        for pair in ["ru-en", "ru-ko", "ru-en"] {
            let mode = crate::view::MODES.iter().position(|m| m.0 == pair).unwrap();
            let mut worker = Service::installed(root.clone(), pair).unwrap();
            let mut router = crate::language::Router::default();
            let mut reverse = None;
            configure(1, 0);
            // The previous target must never flash during a route change.
            assert_eq!(host(body, &mut buf, 0x333333), 0);
            let start = Instant::now();
            let translated = loop {
                assert!(worker.poll() && start.elapsed() < Duration::from_secs(30));
                let n = host(body, &mut buf, 0x333333);
                if n > 0 {
                    break std::str::from_utf8(&buf[..n]).unwrap().to_owned();
                }
                tick(
                    Page::Cp1251,
                    mode,
                    Some(&mut worker),
                    &root,
                    &mut reverse,
                    &mut router,
                );
                router.poll();
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_ne!(translated.as_bytes(), body);
            assert_eq!(worker.revision, 1);
            // Repeated rows after scrolling may have different base colors.
            for base in [0x123456, 0x333333, 0xffffff] {
                let n = host(body, &mut buf, base);
                assert_eq!(&buf[..n], translated.as_bytes());
            }
            assert!(worker.available() && QUEUE.lock().unwrap().pending.is_empty());
            results.push(translated);
            configure(0, 0);
            assert_eq!(host(body, &mut buf, 0x333333), 0);
            assert!(QUEUE.lock().unwrap().pending.is_empty());
        }
        assert!(results[0].contains("car"));
        assert_ne!(results[0], results[1]);
        assert_eq!(results[0], results[2]);
    }

    #[test]
    #[ignore = "requires installed offline ru-en and en-ru models"]
    fn shared_admission_preserves_revisions_and_reuses_one_decoded_request() {
        use crate::{gta, language::Router, scheduler::{Cycle, Scheduler}};
        use samp_text::{glyphs::Surface as Display, presentation::Field};
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mode = crate::view::MODES.iter().position(|m| m.0 == "ru-en").unwrap();
        let mut worker = Service::installed(root.clone(), "ru-en").unwrap();
        let mut reverse = Some(Reverse::shared(Service::installed(root.clone(), "en-ru").unwrap()));
        let mut router = Router::default();
        let mut display = gta::Worker::default();
        let mut scheduler = Scheduler::default();
        let cold = Instant::now();
        let back = reverse.as_mut().unwrap().inner();
        while !worker.ready || !back.ready {
            assert!(worker.poll() && back.poll() && cold.elapsed().as_secs() < 60);
            std::thread::sleep(Duration::from_millis(2));
        }
        configure(15 | 256, 0);
        gta::configure(true);
        let plain = "Чай";
        let encoded = Page::Cp1251.encode_chat(plain, 32).unwrap();
        let history = Document::new(&encoded, Page::Cp1251, &[]).unwrap();
        let surfaces = [Surface::Dialog, Surface::Chat, Surface::Bubble, Surface::Label];
        let raw = |kind| if kind == Surface::Chat { plain.as_bytes() } else { encoded.as_slice() };
        let draw = |out: &mut [u8]| gta::replacement(
            Field::Global(0), Display::TextDraw { font: 1 }, 1,
            &[141, 97, 157], None, out,
        );
        let mut out = [0; 32];
        assert!(!draw(&mut out));
        let draft = b"Where is the airport?";
        assert!(unsafe { outgoing(draft.as_ptr(), draft.len() as u32) });
        let start = Instant::now();
        loop {
            assert!(worker.poll() && start.elapsed().as_secs() < 20);
            let mut q = QUEUE.lock().unwrap();
            let ready = surfaces.map(|kind| q.presentation(kind, raw(kind), 0xffffff));
            let sent = q.reply.clone();
            drop(q);
            let mut previous = None;
            Cycle {
                page: Page::Cp1251, mode, root: &root, service: Some(&mut worker),
                router: &mut router, reverse: &mut reverse, display: Some(&mut display),
            }.dispatch(&mut scheduler, |svc, _| {
                previous = render(&history, svc.unwrap(), 1, false).tagged(0xffffff);
            });
            if draw(&mut out) && ready.iter().all(Option::is_some)
                && let (Some(answer), Some(reply)) = (previous, sent)
            {
                assert!(answer.eq_ignore_ascii_case("tea"));
                assert!(ready.iter().flatten().all(|v| v == &answer));
                assert_eq!(&out[..3], answer.as_bytes());
                assert_eq!(worker.revision, 1);
                assert!(reply.contains("аэропорт"));
                assert_eq!(reverse.as_mut().unwrap().inner().revision, 1);
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        invalidate_translations();
        assert!(!draw(&mut out));
        assert!(surfaces.iter().all(|&kind| QUEUE.lock().unwrap().result(kind, raw(kind)).is_none()));
        gta::configure(false);
        configure(0, 0);
    }

    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn pool_under_chat_load() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut service = Service::launch(root.clone(), "ru-en", false).unwrap();
        let mode = crate::view::MODES
            .iter()
            .position(|m| m.0 == "ru-en")
            .unwrap();
        let mut reverse = None;
        let mut router = crate::language::Router::default();
        let strings: Vec<_> = include_str!("../../../bench/rp.tsv")
            .lines()
            .chain(include_str!("../../../bench/unseen.tsv").lines())
            .map(|line| line.split_once('\t').unwrap().0)
            .collect();
        configure(8, 3);
        let lines = &strings[..40];
        let visible = lines.last().unwrap().as_bytes();
        let nearest = lines[38].as_bytes();
        {
            let mut q = QUEUE.lock().unwrap();
            q.labels.eye = Some(([0.; 3], Instant::now()));
            for (id, text) in lines.iter().enumerate() {
                q.sample(id, Some(text.as_bytes()));
                if id < 39 {
                    q.labels.rank(id, Some([(39 - id) as f32, 0., 0.]));
                }
            }
        }
        let cold = Instant::now();
        while !service.ready {
            assert!(service.poll() && cold.elapsed().as_secs() < 180);
            std::thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        let mut visible_at = None;
        let mut nearest_at = None;
        let mut chat = 40;
        let mut chat_since = start;
        let mut chat_times = Vec::new();
        let mut tick_times = Vec::new();
        let mut completions = Vec::new();
        let mut scheduler = crate::scheduler::Scheduler::default();
        loop {
            let now = Instant::now();
            assert!(service.poll() && start.elapsed().as_secs() < 60);
            {
                let mut q = QUEUE.lock().unwrap();
                q.labels.eye = Some(([0.; 3], now));
                if visible_at.is_none() {
                    q.observe(Surface::Label, visible, now);
                }
            }
            crate::scheduler::Cycle {
                page: Page::Utf8, mode, root: &root, service: Some(&mut service),
                router: &mut router, reverse: &mut reverse, display: None,
            }.dispatch(&mut scheduler, |worker, _| {
                let worker = worker.unwrap();
                if chat < strings.len() {
                    let key = strings[chat];
                    worker.request(key);
                    if worker.cache.contains_key(key) {
                        chat_times.push(chat_since.elapsed().as_micros());
                        chat_since = Instant::now();
                        chat += 1;
                    }
                }
            });
            tick_times.push(now.elapsed().as_micros());
            let q = QUEUE.lock().unwrap();
            if q.labels.get(visible).is_some() {
                visible_at.get_or_insert(start.elapsed());
            }
            if q.labels.get(nearest).is_some() {
                nearest_at.get_or_insert(start.elapsed());
            }
            let count = lines
                .iter()
                .filter(|s| q.labels.get(s.as_bytes()).is_some())
                .count();
            if count > completions.len() {
                completions.resize(count, start.elapsed());
            }
            if count == lines.len() && chat == strings.len() {
                for line in lines {
                    assert!(matches!(
                        q.labels.get(line.as_bytes()),
                        Some(Ready::Text(_))
                    ));
                }
                break;
            }
            drop(q);
            std::thread::sleep(Duration::from_millis(8));
        }
        let before = service.revision;
        println!(
            "40 labels and 20 chat messages: first={}ms visible={}ms nearest={}ms last={}ms worker completions={before}",
            completions[0].as_millis(),
            visible_at.unwrap().as_millis(),
            nearest_at.unwrap().as_millis(),
            completions.last().unwrap().as_millis()
        );
        assert!(visible_at.unwrap() < *completions.last().unwrap());
        assert!(nearest_at.unwrap() < *completions.last().unwrap());
        assert_eq!(before, strings.len() as u64);
        chat_times.sort_unstable();
        tick_times.sort_unstable();
        println!(
            "pool load chat service p95={}us worker tick p95={}us",
            chat_times[(chat_times.len() * 95).div_ceil(100) - 1],
            tick_times[(tick_times.len() * 95).div_ceil(100) - 1]
        );
        let mut buf = [0; 8192];
        for line in lines {
            assert_ne!(
                unsafe {
                    surface_text(
                        3,
                        8,
                        line.as_ptr(),
                        line.len() as u32,
                        buf.as_mut_ptr(),
                        8192,
                        0xffffff,
                    )
                },
                0
            );
        }
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        configure(8, 3);
        assert!(
            QUEUE
                .lock()
                .unwrap()
                .result(Surface::Label, visible)
                .is_none()
        );
    }
    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn reconnect_discards_in_flight_dialog_and_draft() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mode = crate::view::MODES
            .iter()
            .position(|m| m.0 == "ru-en")
            .unwrap();
        let window = "Выберите действие".as_bytes();
        let draft = b"Where is the airport?";
        let read = || {
            let mut buffer = [0u8; 1024];
            unsafe { outgoing_result(buffer.as_mut_ptr(), buffer.len() as u32) }
        };
        let mut previous = None;
        for session in 0..2 {
            configure(2 | 256, 3);
            let mut worker = Service::launch(root.clone(), "ru-en", false).unwrap();
            let mut reverse = Some(Reverse::shared(
                Service::launch(root.clone(), "en-ru", false).unwrap(),
            ));
            let mut router = crate::language::Router::default();
            let start = Instant::now();
            let back = reverse.as_mut().unwrap().inner();
            while !worker.ready || !back.ready {
                assert!(worker.poll() && back.poll() && start.elapsed().as_secs() < 60);
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(read(), 0);
            QUEUE
                .lock()
                .unwrap()
                .observe(Surface::Dialog, window, Instant::now());
            if let Some(epoch) = previous {
                let mut stale = QUEUE.lock().unwrap().front_work().unwrap();
                stale.epoch = epoch;
                publish(Output::Failed, stale);
                let q = QUEUE.lock().unwrap();
                assert!(q.result(Surface::Dialog, window).is_none());
                assert_eq!(q.pending.len(), 1);
            }
            assert!(unsafe { outgoing(draft.as_ptr(), draft.len() as u32) });
            tick(
                Page::Utf8,
                mode,
                Some(&mut worker),
                &root,
                &mut reverse,
                &mut router,
            );
            assert!(!worker.available() && !reverse.as_mut().unwrap().inner().available());
            if session == 0 {
                previous = Some(translation_epoch());
                configure(0, 3);
                assert_eq!(read(), 0);
                continue;
            }
            // Hold both deliveries for longer than the draw subscription.
            // Change the editor while the previous revision is still in flight.
            let latest = b"Where is the station?";
            assert!(unsafe { outgoing(latest.as_ptr(), latest.len() as u32) });
            std::thread::sleep(Duration::from_millis(800));
            assert_eq!(read(), 0);
            assert!(QUEUE.lock().unwrap().next(Instant::now()).is_none());
            let resumed = Instant::now();
            loop {
                assert!(worker.poll() && resumed.elapsed().as_secs() < 30);
                QUEUE
                    .lock()
                    .unwrap()
                    .observe(Surface::Dialog, window, Instant::now());
                tick(
                    Page::Utf8,
                    mode,
                    Some(&mut worker),
                    &root,
                    &mut reverse,
                    &mut router,
                );
                if read() == 1
                    && matches!(
                        QUEUE.lock().unwrap().result(Surface::Dialog, window),
                        Some(Ready::Text(_))
                    )
                {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(worker.revision, 1);
            let back = reverse.as_mut().unwrap().inner();
            assert_eq!(back.revision, 2);
            let q = QUEUE.lock().unwrap();
            assert_eq!(q.reply.as_ref(), back.cache.get("Where is the station?"));
            assert_ne!(q.reply.as_ref(), back.cache.get("Where is the airport?"));
            drop(q);
            invalidate_translations();
            assert_eq!(read(), 0);
        }
        configure(0, 0);
    }

    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn announcement_burst() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let docs: Vec<_> = include_str!("../../../bench/rp.tsv")
            .lines()
            .take(30)
            .map(|line| {
                Document::new(line.split_once('\t').unwrap().0.as_bytes(), Page::Utf8, &[]).unwrap()
            })
            .collect();
        assert_eq!(docs.len(), 30);
        for priority in [false, true] {
            configure(2 | 4 | 256, 3);
            let mut worker = Service::launch(root.clone(), "ru-en", false).unwrap();
            let mut reverse = Some(Reverse::shared(
                Service::launch(root.clone(), "en-ru", false).unwrap(),
            ));
            let mut router = crate::language::Router::default();
            let mode = crate::view::MODES
                .iter()
                .position(|m| m.0 == "ru-en")
                .unwrap();
            let cold = Instant::now();
            let back = reverse.as_mut().unwrap().inner();
            while !worker.ready || !back.ready {
                assert!(worker.poll() && back.poll() && cold.elapsed().as_secs() < 180);
                std::thread::sleep(Duration::from_millis(5));
            }
            let start = Instant::now();
            let mut done = vec![None; docs.len()];
            let mut first = None;
            let mut final_at = None;
            let mut dialog = None;
            let mut bubble = None;
            let mut fallback = 0;
            let input = b"Where is the airport?";
            let window = "Выберите действие".as_bytes();
            let speech = "Я уже в пути.".as_bytes();
            assert!(unsafe { outgoing(input.as_ptr(), input.len() as u32) });
            let mut costs = Vec::new();
            while done.contains(&None) || dialog.is_none() || bubble.is_none() || final_at.is_none()
            {
                let t = Instant::now();
                assert!(worker.poll() && t.duration_since(start).as_secs() < 60);
                {
                    let mut q = QUEUE.lock().unwrap();
                    if dialog.is_none() {
                        q.observe(Surface::Dialog, window, t);
                    }
                    if bubble.is_none() {
                        q.observe(Surface::Bubble, speech, t);
                    }
                }
                // Compare FIFO admission after the same 30 entries against the session order.
                if priority || !done.contains(&None) {
                    tick(
                        Page::Utf8,
                        mode,
                        Some(&mut worker),
                        &root,
                        &mut reverse,
                        &mut router,
                    );
                }
                for (i, doc) in docs.iter().enumerate() {
                    if done[i].is_some() {
                        continue;
                    }
                    match render(doc, &mut worker, 1, false) {
                        Output::Pending => continue,
                        Output::Failed => fallback += 1,
                        _ => {}
                    }
                    done[i] = Some(start.elapsed().as_millis());
                }
                let q = QUEUE.lock().unwrap();
                let elapsed = start.elapsed().as_millis();
                if q.reply.is_some() || q.preview.is_some() {
                    first.get_or_insert(elapsed);
                }
                if let Some(reply) = &q.reply {
                    assert!(!reply.is_empty());
                    final_at.get_or_insert(elapsed);
                }
                if let Some(value) = q.result(Surface::Dialog, window) {
                    assert!(matches!(value, Ready::Text(_)));
                    dialog.get_or_insert(elapsed);
                }
                if let Some(value) = q.result(Surface::Bubble, speech) {
                    assert!(matches!(value, Ready::Text(_)));
                    bubble.get_or_insert(elapsed);
                }
                drop(q);
                costs.push(t.elapsed().as_micros());
                std::thread::sleep(Duration::from_millis(16));
            }
            costs.sort_unstable();
            done.sort_unstable();
            println!(
                "burst priority={priority} cold={}ms first={}ms final={}ms dialog={}ms bubble={}ms chat_p95={}ms fallback={fallback} tick_p95={}us",
                start.duration_since(cold).as_millis(),
                first.unwrap(),
                final_at.unwrap(),
                dialog.unwrap(),
                bubble.unwrap(),
                done[28].unwrap(),
                costs[costs.len() * 95 / 100]
            );
            if priority {
                assert!(dialog < done[28] && bubble < done[28]);
            }
        }
        configure(0, 0);
    }
    #[test]
    #[ignore = "release microbenchmark, not a game frame"]
    fn repeated_draw_cost() {
        let mut q = Queue::default();
        let mut samples = Vec::new();
        for _ in 0..10000 {
            let start = Instant::now();
            for id in 0..32u8 {
                q.observe(Surface::Label, &[id; 64], start);
            }
            samples.push(start.elapsed().as_nanos());
        }
        samples.sort_unstable();
        println!("32 draw observations p95 {} ns", samples[9500]);
        assert_eq!(q.pending.len(), 32);
    }
    #[test]
    fn visible_speech_precedes_chat_without_evicting_the_dialog() {
        let mut q = Queue::default();
        let now = Instant::now();
        for id in 0..31 {
            q.observe(Surface::Chat, &[id], now);
        }
        q.observe(Surface::Dialog, b"dialog", now);
        q.observe(Surface::Bubble, b"speech", now);
        assert_eq!(q.pending.len(), 32);
        assert_eq!(q.next(now).unwrap().as_ref(), b"dialog");
        q.complete(
            Surface::Dialog,
            b"dialog".to_vec(),
            Ready::Text("ready".into()),
        );
        assert_eq!(q.next(now).unwrap().as_ref(), b"speech");
        q.complete(
            Surface::Bubble,
            b"speech".to_vec(),
            Ready::Text("ready".into()),
        );
        for (index, job) in q.pending.iter().enumerate() {
            assert_eq!(job.kind, Surface::Chat);
            assert_eq!(job.raw.as_ref(), [index as u8]);
        }
    }

    #[test]
    fn saturated_slow_queue_serves_dialog_speech_and_old_chat() {
        let mut q = Queue::default();
        let start = Instant::now();
        for frame in 0..=5 {
            let now = start + Duration::from_millis(frame * 500);
            for id in 0..32 {
                q.observe(Surface::Chat, &[id], now);
            }
        }
        let now = start + Duration::from_millis(2500);
        q.observe(Surface::Dialog, b"window", now);
        q.observe(Surface::Bubble, b"speech", now);
        assert_eq!(q.pending.len(), 32);
        for (kind, expected) in [
            (Surface::Chat, &[0u8][..]),
            (Surface::Dialog, b"window"),
            (Surface::Chat, &[1]),
            (Surface::Bubble, b"speech"),
        ] {
            for _ in 0..20 {
                assert_eq!(q.next(now).as_deref(), Some(expected));
            }
            assert_eq!(q.pending.front().unwrap().kind, kind);
            q.complete(kind, expected.to_vec(), Ready::Text("ready".into()));
        }
        assert_eq!(q.pending.len(), 28);
        for (i, job) in q.pending.iter().enumerate() {
            assert_eq!(job.kind, Surface::Chat);
            assert_eq!(job.raw.as_ref(), [(i + 2) as u8]);
        }
    }

    #[test]
    fn thirty_changing_labels_do_not_displace_current_speech() {
        let mut q = Queue::default();
        let start = Instant::now();
        for frame in 0..60 {
            let now = start + Duration::from_millis(frame * 100);
            for id in 0..30 {
                let raw = format!("Countdown {id} {}", 60 - frame);
                q.sample(id, Some(raw.as_bytes()));
                q.observe(Surface::Label, raw.as_bytes(), now);
            }
            q.observe(Surface::Bubble, b"speech", now);
            q.observe(Surface::Dialog, b"window", now);
            assert_eq!(q.pending.len(), 32);
            assert_eq!(q.next(now).unwrap().as_ref(), b"window");
            q.complete(Surface::Dialog, b"window".to_vec(), Ready::Text("ok".into()));
            assert_eq!(q.next(now).unwrap().as_ref(), b"speech");
            q.complete(Surface::Bubble, b"speech".to_vec(), Ready::Text("ok".into()));
        }
        for id in 0..30 {
            q.sample(id, None);
        }
        assert!(q.pending.is_empty());
        assert!(q.labels.next(false).is_none());
    }

    #[test]
    fn countdown_first_draw_uses_current_bytes_even_during_queue_contention() {
        use crate::pipeline::{Answer, Engine};
        struct Clock;
        impl Engine for Clock {
            fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
                assert_eq!(text, "До старта");
                Answer::Final("Starts in")
            }
            fn alignment(&self) -> crate::pipeline::Alignment {
                crate::pipeline::Alignment::ColorsAndIntegers
            }
        }
        let _lock = FIXTURE.lock().unwrap();
        let draw = |text: &str| {
            let bytes = Page::Cp1251.encode_display(text, 128).unwrap();
            let mut out = [0; 256];
            let n = unsafe {
                surface_text(0, 8, bytes.as_ptr(), bytes.len() as u32, out.as_mut_ptr(), 256, 0xffffff)
            };
            (n & 0x7fff_ffff != 0).then(|| out[..(n & 0x7fff_ffff) as usize].to_vec())
        };
        configure(8, 0);
        let seed = "{FFAA00}До старта 01:00";
        let _ = draw(seed);
        let task = QUEUE.lock().unwrap().front_work().unwrap();
        let doc = Document::new(&task.raw, Page::Cp1251, &[]).unwrap();
        assert!(render_label(&doc, &mut Clock, task));
        {
            // Before the next pool scan, including a busy worker queue.
            let _busy = QUEUE.lock().unwrap();
            assert_eq!(draw("{FFAA00}До старта 00:59").as_deref(), Some(&b"{FFAA00}Starts in 00:59"[..]));
        }
        assert_eq!(draw("{CCAA00}До старта 00:58").as_deref(), Some(&b"{CCAA00}Starts in 00:58"[..]));
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        let _ = draw("{CCAA00}До старта 5 минут");
        let _ = draw("{CCAA00}До финиша 00:57");
        assert_eq!(QUEUE.lock().unwrap().pending.len(), 2);
        invalidate_translations();
        let _ = draw(seed);
        assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
        configure(0, 0);
    }

    #[test]
    #[ignore = "requires installed offline ru-en model"]
    fn thirty_live_clocks_keep_current_fields_without_new_requests() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut service = Service::installed(root, "ru-en").unwrap();
        let start = Instant::now();
        let seed = Document::new("До старта 01:00".as_bytes(), Page::Utf8, &[]).unwrap();
        let first = loop {
            assert!(service.poll() && start.elapsed() < Duration::from_secs(60));
            if let Some(value) = render(&seed, &mut service, 8, false).tagged(0xffffff) {
                break value;
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        let prefix = first.strip_suffix("01:00").unwrap();
        assert_ne!(prefix, "До старта ");
        let revision = service.revision;
        let mut timings = Vec::new();
        let mut passes = 0;
        let mut draws = Vec::new();
        configure(8, 3);
        for seconds in (0..60).rev() {
            let rows: Vec<_> = (0..30).map(|id| {
                let suffix = format!("00:{seconds:02}\t{{FF0000}}{id}:{{00FF00}}{seconds}");
                (format!("До старта {suffix}"), format!("{prefix}{suffix}"))
            }).collect();
            {
                let mut q = QUEUE.lock().unwrap();
                for (id, (text, expected)) in rows.iter().enumerate() {
                    if seconds % 10 == 0 {
                        q.sample(id, None);
                    }
                    q.sample(id, Some(text.as_bytes()));
                    let draw = Instant::now();
                    let shown = q.presentation(Surface::Label, text.as_bytes(), 0xffffff);
                    if seconds == 59 {
                        assert!(shown.is_none());
                    } else {
                        draws.push(draw.elapsed());
                        assert_eq!(shown.as_ref(), Some(expected), "first draw of a new value");
                    }
                }
                assert_eq!(q.pending.len(), if seconds == 59 { rows.len() } else { 0 });
            }
            let budget = if seconds == 59 { 30 } else { 0 };
            for _ in 0..budget {
                let tick = Instant::now();
                labels_tick(Page::Utf8, Some(&mut service));
                timings.push(tick.elapsed());
                passes += 1;
                assert!(service.available() && service.revision == revision);
                if QUEUE.lock().unwrap().pending.is_empty() {
                    break;
                }
            }
            let mut q = QUEUE.lock().unwrap();
            assert!(q.pending.is_empty());
            assert!(q.labels.next(false).is_none());
            for (text, expected) in &rows {
                assert_eq!(q.presentation(Surface::Label, text.as_bytes(), 0xffffff).as_ref(), Some(expected));
            }
        }
        timings.sort_unstable();
        draws.sort_unstable();
        assert_eq!(draws.len(), 30 * 59);
        assert_eq!(service.revision, revision);
        println!("warm clock first draws={} fallbacks=0 p95={:?}", draws.len(), draws[(draws.len()*95).div_ceil(100)-1]);
        println!("30 live labels x 60 updates, model requests=0, passes={passes}, worker pass p95={:?}", timings[(timings.len()*95).div_ceil(100)-1]);
        configure(0, 0);
    }

    #[test]
    fn a_reopened_surface_rejects_the_previous_subscription() {
        let _lock = FIXTURE.lock().unwrap();
        let now = Instant::now();
        for kind in [Surface::Dialog, Surface::Chat, Surface::Bubble, Surface::Label] {
            let mut q = Queue::default();
            q.observe(kind, b"same", now);
            let first = q.front_work().unwrap();
            q.observe(kind, b"same", now);
            assert!(Arc::ptr_eq(&first.raw, &q.front_work().unwrap().raw));
            q.observe(kind, b"same", now + Duration::from_secs(1));
            let second = q.front_work().unwrap();
            assert!(!Arc::ptr_eq(&first.raw, &second.raw));
            q.deliver(first, Ready::Text("old".into()));
            assert!(q.result(kind, b"same").is_none());
            assert_eq!(q.pending.len(), 1);
            q.deliver(second, Ready::Text("current".into()));
            assert!(matches!(q.result(kind, b"same"), Some(Ready::Text(v)) if v == "current"));
            assert!(q.pending.is_empty());
        }
    }

    #[test]
    fn aging_promotes_visible_labels() {
        let mut q = Queue::default();
        let start = Instant::now();
        q.observe(Surface::Label, b"old", start);
        for n in 1..=5 {
            let now = start + Duration::from_millis(n * 500);
            q.observe(Surface::Label, b"old", now);
            q.observe(Surface::Dialog, b"dialog", now);
            let result = q.next(now).unwrap();
            assert_eq!(
                result.as_ref(),
                if n < 4 {
                    b"dialog".as_slice()
                } else {
                    b"old".as_slice()
                }
            );
        }
    }
    #[test]
    fn label_values_follow_the_current_subscription() {
        let mut q = Queue {
            flags: Surface::Label as u32,
            ..Default::default()
        };
        let first = "До старта 01:00".as_bytes();
        let second = "До старта 00:59".as_bytes();
        q.sample(1, Some(first));
        q.sample(2, Some(first));
        q.sample(3, Some(second));
        let initial = q.labels.ticket(first).unwrap();
        q.sample(1, Some(second));
        // The outstanding reply still belongs to the second subscription.
        assert!(
            q.labels
                .complete(first, Some(&initial), Ready::Text("Start in 01:00".into()))
                .is_ok()
        );
        assert!(q.presentation(Surface::Label, second, 0).is_none());
        assert_eq!(
            q.presentation(Surface::Label, first, 0).unwrap(),
            "Start in 01:00"
        );
        let old = q.labels.ticket(second).unwrap();
        q.sample(1, None);
        q.sample(3, Some(first));
        q.sample(1, Some(second));
        assert!(
            q.labels
                .complete(second, Some(&old), Ready::Text("late".into()))
                .is_err()
        );
        assert!(q.presentation(Surface::Label, second, 0).is_none());
        let current = q.labels.ticket(second).unwrap();
        assert!(
            q.labels
                .complete(second, Some(&current), Ready::Text("Start in 00:59".into()))
                .is_ok()
        );
        assert_eq!(
            q.presentation(Surface::Label, second, 0).unwrap(),
            "Start in 00:59"
        );
    }

    #[test]
    fn last_label_cancels_only_its_visible_work() {
        let mut q = Queue::default();
        let now = Instant::now();
        q.sample(9, Some(b"same"));
        q.sample(10, Some(b"same"));
        let ticket = q.labels.ticket(b"same").unwrap();
        q.observe(Surface::Label, b"same", now);
        q.observe(Surface::Bubble, b"same", now);
        q.sample(9, Some(b"changed"));
        assert_eq!(q.pending.len(), 2);
        q.sample(10, None);
        assert_eq!(q.pending.len(), 1);
        assert_eq!(q.pending[0].kind, Surface::Bubble);
        q.sample(10, Some(b"same"));
        assert!(
            q.labels
                .complete(b"same", Some(&ticket), Ready::Text("late".into()))
                .is_err()
        );
        assert!(q.result(Surface::Label, b"same").is_none());
    }
    #[test]
    fn expired_queue_accepts_first_draw() {
        let mut q = Queue::default();
        let now = Instant::now();
        for n in 0..32u8 {
            q.observe(Surface::Dialog, &[n], now);
        }
        let later = now + Duration::from_secs(3);
        q.observe(Surface::Dialog, b"new", later);
        assert_eq!(q.next(later).unwrap().as_ref(), b"new");
        assert_eq!(q.pending.len(), 1);
    }
    #[test]
    fn first_sweep_adopts_visible_result() {
        let mut q = Queue::default();
        q.complete(
            Surface::Label,
            b"line".to_vec(),
            Ready::Text("ready".into()),
        );
        q.sample(7, Some(b"line"));
        q.sample(8, Some(b"line"));
        assert!(q.labels.next(false).is_none());
        assert!(q.ready_order.is_empty());
        q.sample(7, None);
        assert!(q.result(Surface::Label, b"line").is_some());
        q.sample(8, None);
        assert!(q.result(Surface::Label, b"line").is_none());
    }
    #[test]
    fn presentation_cache_is_scoped_to_source() {
        let mut q = Queue::default();
        for kind in [Surface::Dialog, Surface::Label, Surface::Bubble] {
            q.observe(kind, b"same", Instant::now());
        }
        q.complete(
            Surface::Bubble,
            b"same".to_vec(),
            Ready::Text("other route".into()),
        );
        assert_eq!(q.pending.len(), 2);
        assert!(q.result(Surface::Dialog, b"same").is_none());
        assert!(q.result(Surface::Label, b"same").is_none());
    }
    #[test]
    fn consecutive_bubbles_use_each_native_byte_length() {
        let _lock = FIXTURE.lock().unwrap();
        configure(4, 3);
        // The native renderer can reuse one allocation. Its old suffix must
        // not enter the next request, even when a short message is a prefix.
        let mut source = [0xfe; 256];
        let mut output = [0xac; 256];
        let draw = |source: &[u8], len: usize, output: &mut [u8]| unsafe {
            surface_text(
                3, 4, source.as_ptr(), len as u32, output.as_mut_ptr(),
                output.len() as u32, 0xffffff,
            ) & 0x7fff_ffff
        };
        for (text, answer) in [
            ("Стой у ворот до приезда автобуса.", "Stay by the gate until the bus arrives."),
            ("Стой", "Stop"),
            ("잠깐만 기다려 주세요.", "Wait a moment."),
        ] {
            source[..text.len()].copy_from_slice(text.as_bytes());
            let before = source;
            let _ = draw(&source, text.len(), &mut output);
            {
                let mut q = QUEUE.lock().unwrap();
                let work = q.front_work().unwrap();
                assert_eq!(work.kind, Surface::Bubble);
                assert_eq!(work.raw.as_ref(), text.as_bytes());
                assert!(q.deliver(work, Ready::Text(answer.to_owned())));
                assert!(q.pending.is_empty());
            }
            output.fill(0xac);
            let n = draw(&source, text.len(), &mut output) as usize;
            assert_eq!(&output[..n], answer.as_bytes());
            assert_eq!(&output[n..n + 2], &[0, 0xac]);
            assert_eq!(source, before);
        }
        configure(0, 0);
    }

    #[test]
    fn r3_label_draw_preserves_attachments_and_visibility_inputs() {
        let _lock = FIXTURE.lock().unwrap();
        const STRIDE: usize = 29;
        const NONE: u16 = u16::MAX;
        let mut pool = vec![0u8; labels::COUNT * (STRIDE + 4)];
        let mut strings = [[0u8; 128]; 3];
        let cases = [
            ("Player", "Passenger", 17u16, NONE, 0.25f32, 120.0f32, 1u8),
            ("Car", "Taxi", NONE, 92, 0.5, 80., 0),
            ("Stop", "Station", NONE, NONE, 40., 5., 1),
        ];
        for (id, &(text, _, player, vehicle, x, distance, walls)) in cases.iter().enumerate() {
            strings[id][..text.len()].copy_from_slice(text.as_bytes());
            let record = &mut pool[id * STRIDE..][..STRIDE];
            record[..4].copy_from_slice(&(strings[id].as_ptr() as usize).to_le_bytes());
            record[4..8].copy_from_slice(&0x80ccffeeu32.to_le_bytes());
            record[8..12].copy_from_slice(&x.to_le_bytes());
            record[20..24].copy_from_slice(&distance.to_le_bytes());
            record[24] = walls;
            record[25..27].copy_from_slice(&player.to_le_bytes());
            record[27..29].copy_from_slice(&vehicle.to_le_bytes());
            pool[STRIDE * labels::COUNT + id * 4] = 1;
        }
        let before = (pool.clone(), strings);
        configure(0, 3);
        sample_labels(pool.as_ptr() as usize);
        assert!(QUEUE.lock().unwrap().labels.next(false).is_none());
        configure(8, 3);
        QUEUE.lock().unwrap().labels.eye = Some(([0.; 3], Instant::now()));
        sample_labels(pool.as_ptr() as usize);
        {
            let mut q = QUEUE.lock().unwrap();
            // An attachment's small local offset is not a world distance.
            // Background translation never promotes an unseen label to a draw.
            assert!(q.pending.is_empty());
            q.labels.eye = Some(([0.; 3], Instant::now()));
            for id in [2, 0, 1] {
                let raw = q.labels.next(false).unwrap();
                assert_eq!(raw.as_ref(), cases[id].0.as_bytes());
                let work = Work {
                    kind: Surface::Label, raw, epoch: translation_epoch(), pooled: true,
                };
                assert!(q.deliver(work, Ready::Text(cases[id].1.to_owned())));
            }
            assert!(q.labels.next(false).is_none() && q.pending.is_empty());
        }
        // Simulate only the two draws chosen by the client. The third label
        // is ready but outside its draw distance. There is no synthetic draw.
        for id in [0, 1] {
            let (text, answer, ..) = cases[id];
            let mut out = [0u8; 128];
            let n = unsafe {
                surface_text(3, 8, strings[id].as_ptr(), text.len() as u32,
                             out.as_mut_ptr(), out.len() as u32, 0x80ccffee)
            } & 0x7fff_ffff;
            assert_eq!(&out[..n as usize], answer.as_bytes());
        }
        assert_eq!(pool, before.0);
        assert_eq!(strings, before.1);
        configure(0, 0);
    }

    #[test]
    fn subscribers_expire_independently() {
        let mut q = Queue::default();
        let now = Instant::now();
        q.observe(Surface::Bubble, b"same", now);
        q.observe(Surface::Label, b"same", now + Duration::from_millis(600));
        assert_eq!(q.next(now + Duration::from_millis(800)).unwrap().as_ref(), b"same");
        assert_eq!(q.pending.len(), 1);
        assert_eq!(q.pending[0].kind, Surface::Label);
    }
    #[test]
    fn bubble_retries_only_on_draw_after_deadline() {
        let _lock = FIXTURE.lock().unwrap();
        configure(4, 3);
        let mut buf = [0; 128];
        let mut draw = || unsafe {
            surface_text(3, 4, b"speech".as_ptr(), 6, buf.as_mut_ptr(), 128, 0xffffff)
        };
        let complete = |value| {
            QUEUE
                .lock()
                .unwrap()
                .complete(Surface::Bubble, b"speech".to_vec(), value)
        };
        complete(Ready::RetryAt(Instant::now() + Duration::from_secs(30)));
        assert_eq!(draw(), 0);
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        complete(Ready::RetryAt(Instant::now()));
        for _ in 0..4 {
            assert_eq!(draw(), 0);
        }
        assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
        complete(Ready::Text("ready".into()));
        assert_ne!(draw(), 0);
        {
            let q = QUEUE.lock().unwrap();
            assert_eq!(q.ready_order.len(), 1);
            assert!(q.pending.is_empty());
        }
        configure(0, 0);
    }
    #[test]
    fn visible_work_and_eviction() {
        let mut q = Queue::default();
        let now = Instant::now();
        for n in 0..32 {
            q.observe(Surface::Label, &[n], now);
        }
        q.observe(Surface::Bubble, b"speech", now);
        let later = now + Duration::from_millis(500);
        q.observe(Surface::Dialog, b"dialog", later);
        q.observe(Surface::Bubble, b"speech", later);
        assert_eq!(q.pending.len(), 32);
        assert_eq!(q.next(later).unwrap().as_ref(), b"dialog");
        q.complete(
            Surface::Bubble,
            b"speech".to_vec(),
            Ready::Text(String::new()),
        );
        assert_eq!(q.next(later).unwrap().as_ref(), b"dialog");
        q.complete(
            Surface::Dialog,
            b"dialog".to_vec(),
            Ready::Text(String::new()),
        );
        assert!(q.next(now + Duration::from_secs(1)).is_none());
        for i in 0u32..256 {
            q.complete(
                Surface::Dialog,
                i.to_le_bytes().to_vec(),
                Ready::Text("1".into()),
            );
        }
        assert_eq!(q.ready_order.len(), 256);
        assert!(q.result(Surface::Bubble, b"speech").is_none());
        assert!(q.result(Surface::Dialog, &0u32.to_le_bytes()).is_some());
    }
    #[test]
    fn dxut_preserves_foreign_original_without_translation() {
        let _lock = FIXTURE.lock().unwrap();
        for (page, codec, value) in [(0, Page::Cp1251, "Вход"), (2, Page::Cp949, "입구")] {
            configure(0, page);
            let raw = codec.encode_display(value, 32).unwrap();
            let mut out = [0xff; 32];
            let mut lookup = |cap| unsafe {
                surface_text(page, 0x102, raw.as_ptr(), raw.len() as u32, out.as_mut_ptr(), cap, 0xffffff)
            };
            assert_eq!(lookup(value.len() as u32), 0);
            let n = lookup(32) as usize;
            if local_page() == Some(codec) {
                assert_eq!(n, 0);
            } else {
                assert_eq!(&out[..n], value.as_bytes());
                assert_eq!(out[n], 0);
            }
            assert!(QUEUE.lock().unwrap().pending.is_empty());
        }
        configure(0, 0);
    }

    #[test]
    fn dxut_waits_for_a_ready_dialog_row() {
        let _lock = FIXTURE.lock().unwrap();
        configure(2, 0);
        let mut out = [0; 32];
        let raw = b"Station";
        let lookup = |out: &mut [u8; 32]| unsafe {
            surface_text(0, 0x102, raw.as_ptr(), 7, out.as_mut_ptr(), 32, 0xffffff)
        };
        assert_eq!(lookup(&mut out), 0);
        let mut q = QUEUE.lock().unwrap();
        assert_eq!(q.pending.len(), 1);
        q.complete(Surface::Dialog, raw.to_vec(), Ready::Text("Gare".into()));
        drop(q);
        assert_eq!(lookup(&mut out), 4);
        assert_eq!(&out[..5], b"Gare\0");
        configure(0, 0);
        assert_eq!(lookup(&mut out), 0);
    }

    #[test]
    fn closed_dialog_waits_for_a_slow_final_reply_and_sends_once() {
        unsafe extern "C" {
            fn st_check_delayed_reply(step: u32) -> bool;
        }
        let _lock = FIXTURE.lock().unwrap();
        configure(512, 3);
        assert!(unsafe { st_check_delayed_reply(0) });
        QUEUE.lock().unwrap().preview = Some("partial".to_owned());
        std::thread::sleep(Duration::from_millis(2050));
        assert!(unsafe { st_check_delayed_reply(1) });
        QUEUE.lock().unwrap().reply = Some("final".to_owned());
        assert!(unsafe { st_check_delayed_reply(2) });
        assert!(unsafe { st_check_delayed_reply(3) });
        invalidate_translations();
        configure(0, 0);
    }

    #[test]
    fn missing_worker_rejects_an_unfinished_draft() {
        let _lock = FIXTURE.lock().unwrap();
        configure(256 | 512, 3);
        let original = b"Can you pick me up?";
        let mut bytes = *original;
        let mut reverse = None;
        let mut router = crate::language::Router::default();
        assert!(unsafe { outgoing(bytes.as_ptr(), bytes.len() as u32) });
        QUEUE.lock().unwrap().preview = Some("partial".to_owned());
        tick(
            Page::Utf8,
            1,
            None,
            Path::new("."),
            &mut reverse,
            &mut router,
        );
        // A failed request must leave the native field untouched, even if a
        // preview was already available when the worker disconnected.
        assert_eq!(
            unsafe { outgoing_result(bytes.as_mut_ptr(), bytes.len() as u32) },
            -1
        );
        assert_eq!(&bytes, original);
        assert!(QUEUE.lock().unwrap().outgoing.is_none());
        cancel_draft();
        assert_eq!(
            unsafe { outgoing_result(bytes.as_mut_ptr(), bytes.len() as u32) },
            0
        );
        assert!(unsafe { outgoing(bytes.as_ptr(), bytes.len() as u32) });
        assert_eq!(
            unsafe { outgoing_result(bytes.as_mut_ptr(), bytes.len() as u32) },
            0
        );
        configure(0, 0);
    }

    #[test]
    fn single_path_changes_preserve_sibling_work_and_drafts() {
        let _lock = FIXTURE.lock().unwrap();
        configure(15 | 512, 3);
        assert!(unsafe { outgoing_route(b"Reply".as_ptr(), 5, true) });
        let outgoing = outgoing_epoch();
        let display = display_epoch();
        let cef = cef_epoch();
        {
            let mut q = QUEUE.lock().unwrap();
            q.observe(Surface::Dialog, b"First", Instant::now());
            q.observe(Surface::Bubble, b"Second", Instant::now());
        }
        invalidate_routes(crate::online::Changes(2 | 64));
        let q = QUEUE.lock().unwrap();
        assert_eq!(q.pending.len(), 1);
        assert_eq!(q.pending[0].kind, Surface::Bubble);
        assert_eq!(q.outgoing.as_deref(), Some("Reply"));
        assert_eq!(outgoing_epoch(), outgoing);
        assert_eq!(display_epoch(), display);
        assert_eq!(cef_epoch(), cef);
        drop(q);
        configure(0, 0);
    }

    #[test]
    fn route_change_preserves_the_other_direction() {
        use crate::online::Changes;
        let _lock = FIXTURE.lock().unwrap();
        configure(2 | 512, 3);
        let incoming = translation_epoch();
        let outgoing = outgoing_epoch();
        assert!(unsafe { outgoing_route(b"Reply".as_ptr(), 5, true) });
        let revision = draft_revision();
        {
            let mut q = QUEUE.lock().unwrap();
            q.observe(Surface::Dialog, b"First", Instant::now());
            q.preview = Some("partial".into());
        }
        invalidate_routes(Changes(63));
        assert_ne!(translation_epoch(), incoming);
        assert_eq!(outgoing_epoch(), outgoing);
        assert_eq!(draft_revision(), revision);
        let incoming = translation_epoch();
        {
            let mut q = QUEUE.lock().unwrap();
            assert!(q.pending.is_empty());
            assert_eq!(q.revision, revision);
            assert_eq!(q.outgoing.as_deref(), Some("Reply"));
            assert_eq!(q.outgoing_path, 128);
            assert_eq!(q.preview.as_deref(), Some("partial"));
            q.reply = Some("final".into());
            q.observe(Surface::Dialog, b"Second", Instant::now());
        }
        invalidate_routes(Changes(192));
        assert_eq!(translation_epoch(), incoming);
        assert_ne!(outgoing_epoch(), outgoing);
        let q = QUEUE.lock().unwrap();
        assert_eq!(q.pending.len(), 1);
        assert!(q.outgoing.is_none() && q.preview.is_none() && q.reply.is_none());
        drop(q);
        configure(0, 0);
    }

    #[test]
    fn outgoing_path_is_bound_to_the_accepted_revision(){
        let _lock=FIXTURE.lock().unwrap();
        configure(768,3);
        unsafe{
            assert!(outgoing_route(b"Hello".as_ptr(),5,false));
            let revision=QUEUE.lock().unwrap().revision;
            assert_eq!(QUEUE.lock().unwrap().outgoing_path,64);
            assert!(!outgoing_route(b"/help".as_ptr(),5,true));
            assert_eq!(QUEUE.lock().unwrap().outgoing_path,64);
            assert_eq!(QUEUE.lock().unwrap().revision,revision);
            assert!(outgoing_route(b"Reply".as_ptr(),5,true));
            assert_eq!(QUEUE.lock().unwrap().outgoing_path,128);
            assert_ne!(QUEUE.lock().unwrap().revision,revision);
        }
        configure(0,3);
    }
    #[test]
    fn opt_in_and_input_validation() {
        let _lock = FIXTURE.lock().unwrap();
        configure(4, 0);
        let v = b"taxi";
        let mut out = [0u8; 32];
        unsafe {
            assert_eq!(
                surface_text(0, 8, v.as_ptr(), 4, out.as_mut_ptr(), 32, 0),
                0
            );
            assert!(QUEUE.lock().unwrap().pending.is_empty());
            for _ in 0..10 {
                surface_text(0, 4, v.as_ptr(), 4, out.as_mut_ptr(), 32, 0);
            }
            assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
            surface_text(1, 4, b"other".as_ptr(), 5, out.as_mut_ptr(), 32, 0);
            assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
            assert!(outgoing(b"Taxi".as_ptr(), 4));
            let old = QUEUE.lock().unwrap().revision;
            assert!(outgoing(b"Taxi".as_ptr(), 4));
            assert_ne!(old, QUEUE.lock().unwrap().revision);
            QUEUE.lock().unwrap().reply = Some("stale".into());
            let guard = QUEUE.lock().unwrap();
            cancel_draft();
            drop(guard);
            assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 0);
            let epoch = translation_epoch();
            invalidate_translations();
            assert_ne!(epoch, translation_epoch());
            assert!(QUEUE.lock().unwrap().outgoing.is_none());
            QUEUE.lock().unwrap().reply = Some("old".into());
            assert!(outgoing(b"Taxi now".as_ptr(), 8));
            assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 0);
            QUEUE.lock().unwrap().preview = Some("draft".into());
            assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 2);
            assert!(outgoing(b"New".as_ptr(), 3));
            assert_eq!(outgoing_result(out.as_mut_ptr(), 32), 0);
            for cmd in [
                " /pay",
                "/me открывает дверь",
                "/do Закрыто",
                "/sms 152 Привет",
                "/sms Привет 152",
                "/login test",
            ] {
                assert!(!outgoing(cmd.as_ptr(), cmd.len() as u32));
            }
            assert!(!outgoing(b"a\nb".as_ptr(), 3));
        }
    }
}
