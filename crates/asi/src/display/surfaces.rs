//! Visible text has priority over incremental R3-1 label snapshots.
//! No player objects, renderer pointers or dialog input buffers are retained.
#[path = "surfaces/observations.rs"]
pub(crate) mod observations;
#[path = "surfaces/outgoing.rs"]
mod outgoing;
#[path = "surfaces/dialog.rs"]
mod dialog;
#[path = "surfaces/dynamic.rs"]
pub(crate) mod dynamic;
#[path = "surfaces/echo.rs"]
mod echo;
#[path = "surfaces/materials.rs"]
mod materials;
pub(crate) use materials::{OBJECT_TEXT, set_material_input};
pub(crate) use echo::{ChatRows, incoming_utf8, incoming_view};
#[cfg(test)]
use outgoing::{outgoing, outgoing_result, outgoing_route};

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
#[repr(u16)]
enum Surface {
    Chat = 1,
    Dialog = 2,
    Bubble = 4,
    Label = 8,
    Utf8Bubble,
    Utf8Label,
    Material = 256,
}

impl Surface {
    fn is_label(self) -> bool {
        matches!(self, Self::Label | Self::Utf8Label)
    }

    fn route(self) -> u16 {
        match self {
            Self::Utf8Bubble => Self::Bubble as u16,
            Self::Utf8Label => Self::Label as u16,
            _ => self as u16,
        }
    }

    fn settings_bit(self) -> u32 {
        match self {
            Self::Material => OBJECT_TEXT,
            _ => self.route().into(),
        }
    }

    fn epoch(self) -> u32 {
        match self {
            Self::Material => materials::material_epoch(),
            _ => translation_epoch(),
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
            Self::Label | Self::Utf8Label | Self::Material => 3,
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
pub(crate) fn refresh_cef() { CEF_EPOCH.fetch_add(1, Ordering::AcqRel); }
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
    window: dialog::Window,
    samples: observations::Samples,
    dialog_body: bool,
    password_dialog: bool,
    reset_dialog: bool,
    flags: u32,
    receipts: echo::Receipts,
    seen: VecDeque<echo::Seen>,
    labels: labels::Labels,
    page: u32,
    revision: u32,
    ready: HashMap<Surface, HashMap<Arc<[u8]>, Ready>>,
    pending: VecDeque<Job>,
    foreground_due: bool,
    ready_order: VecDeque<(Surface, Arc<[u8]>)>,
    outgoing: Option<String>,
    outgoing_path: u16,
    command: Option<crate::contract::CommandBudget>,
    local_preview: bool,
    reply: Option<String>,
    preview: Option<String>,
}
#[derive(Clone)]
struct Job {
    view: Option<Arc<Document>>,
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
    view: Option<Arc<Document>>,
    raw: Arc<[u8]>,
    kind: Surface,
    epoch: u32,
    pooled: bool,
}
impl Queue {
    #[cfg(test)]
    fn front_work(&self) -> Option<Work> {
        Some(self.work(self.pending.front()?))
    }

    fn work(&self, job: &Job) -> Work {
        let pool = (job.view.is_none() && job.kind == Surface::Label).then(|| self.labels.ticket(&job.raw)).flatten();
        Work {
            view: job.view.clone(),
            pooled: pool.is_some(),
            raw: pool.unwrap_or_else(|| job.raw.clone()),
            kind: job.kind,
            epoch: job.kind.epoch(),
        }
    }

    fn deliver(&mut self, work: Work, ready: Ready) -> bool {
        if work.epoch != work.kind.epoch() {
            return false;
        }
        let Work { kind, raw, pooled, view, .. } = work;
        if let Some(view) = view {
            let Some(i) = self.pending.iter().position(|j| Arc::ptr_eq(&j.raw, &raw)) else {
                return false;
            };
            if let Some(job) = self.pending.remove(i) && i == 0 {
                self.foreground_due = job.promoted;
            }
            let Some(row) = self.seen.iter_mut().find(|row| {
                row.view.as_ref().is_some_and(|v| Arc::ptr_eq(v, &view))
            }) else { return false };
            row.answer = Some(ready);
            return true;
        }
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
        self.enqueue(kind, raw, now, None);
    }
    fn enqueue(&mut self, kind: Surface, raw: &[u8], now: Instant, view: Option<Arc<Document>>) {
        if let Some(job) = self
            .pending
            .iter_mut()
            .find(|j| j.kind == kind && j.raw.as_ref() == raw && match (&j.view, &view) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            })
        {
            if now.saturating_duration_since(job.seen) < Duration::from_millis(750) {
                job.seen = now;
                return;
            }
            self.pending
                .retain(|j| now.saturating_duration_since(j.seen) < Duration::from_millis(750));
        }
        // Expired jobs must not reject the first draw of a new window.
        let capacity = 32 + self.window.len();
        if self.pending.len() >= capacity {
            self.pending
                .retain(|j| now.saturating_duration_since(j.seen) < Duration::from_millis(750));
        }
        if self.pending.len() >= capacity {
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
                view,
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
        // A protected result belongs to a draw, never the text-only pool.
        // Leave matching subscriptions to the visible queue.
        let raw = raw.filter(|bytes| {
            let Some(&page) = Page::ALL.get(self.page as usize) else { return true };
            self.labels.ticket(bytes).is_some()
                || self.receipts.protect_bytes(bytes, page, Instant::now(), || {
                    Document::new(bytes, page, &[])
                }).is_none()
        });
        if let Some(old) = self.labels.update(id, raw) {
            self.pending
                .retain(|j| j.view.is_some() || j.kind != Surface::Label || j.raw.as_ref() != old.as_ref());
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
        self.present_owned(kind, bytes.as_ptr() as usize, bytes, base, Instant::now())
    }
    fn cached_presentation(&mut self, kind: Surface, bytes: &[u8], base: u32) -> Option<String> {
        match self.result(kind, bytes) {
            Some(Ready::Text(value)) => return Some(value.clone()),
            Some(Ready::Styled(value)) => return value.tagged(base),
            Some(Ready::RetryAt(deadline)) if Instant::now() < *deadline => return None,
            _ => {}
        }
        if (kind.is_label() || matches!(kind, Surface::Dialog | Surface::Material))
            && let Some(&page) = Page::ALL.get(self.page as usize)
            && let Some(result) = dynamic::replay(kind, page, bytes)
            && let Some(text) = result.tagged(base).filter(|s| s.len() < 8192)
        {
            // Install the exact current revision before the pool or the
            // visible queue can submit it to the worker a second time.
            if kind == Surface::Label && self.labels.ticket(bytes).is_some() {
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
        if let Some(i) = self.pending.iter().position(|j| j.view.is_none() && j.kind == kind && j.raw.as_ref() == raw)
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
        if self.ready_order.len() >= crate::service::ANSWER_COUNT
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
    configure_session(flags, page, None);
}

pub(crate) fn configure_session(flags: u32, page: u32, trusted: Option<Page>) {
    if let Ok(mut q) = QUEUE.lock() {
        observations::configure(flags);
        materials::configure(flags, trusted.filter(|p| *p as u32 == page));
        EPOCH.fetch_add(1, Ordering::AcqRel);
        DISPLAY_EPOCH.fetch_add(1, Ordering::AcqRel);
        refresh_cef();
        OUTGOING_EPOCH.fetch_add(1, Ordering::AcqRel);
        dynamic::clear_replay();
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
    let Some((codec, local)) = Page::ALL
        .get(page as usize)
        .map(|&p| (p, local_page()))
    else {
        return 0;
    };
    let bytes = unsafe { std::slice::from_raw_parts(raw, len as usize) };
    // DXUT measures the final UTF-8 string before replacing a native call.
    let static_prompt = kind == 0x402;
    let kind = if static_prompt { 0x102 } else { kind };
    let control = kind;
    let panel = matches!(kind, 0x102 | 0x202 | 0x302);
    let kind = match kind {
        2 | 0x102 | 0x202 | 0x302 => Surface::Dialog,
        4 => Surface::Bubble,
        8 => Surface::Label,
        _ => return 0,
    };
    let translated = match QUEUE.try_lock() {
        Ok(mut q) if q.page == page => {
            // preparePrompt passes the immutable server caption separately
            // from the editor, including when the edit control is masked.
            if static_prompt || (kind == Surface::Dialog && !q.password_dialog
                && (!q.dialog_body || matches!(control, 0x202 | 0x302))) {
                q.collect_draw(kind, bytes);
            }
            if panel && q.flags & 2 != 0 { q.note_control(bytes, control); }
            q.presentation(kind, bytes, base)
        }
        // A transient queue lock must not flash the original for a warm timer.
        Err(_) if kind.is_label() || kind == Surface::Dialog => dynamic::replay(kind, codec, bytes).and_then(|v| v.tagged(base)),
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
pub(crate) unsafe extern "C" fn world_text_utf8(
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
    let output = match QUEUE.try_lock() {
        Ok(mut q) => q.presentation(kind, bytes, color),
        Err(_) if kind.is_label() => dynamic::replay(kind, Page::Utf8, bytes).and_then(|v| v.tagged(color)),
        _ => None,
    };
    let Some(result) = output else { return 0 };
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
    owner: usize,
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
        .and_then(|mut q| q.present_owned(Surface::Chat, owner, bytes, base, Instant::now()))
    else {
        return 0;
    };
    unsafe { write_display(value.as_bytes(), out, cap) }
}

fn local_page() -> Option<Page> {
    Page::from_id(unsafe { windows_sys::Win32::Globalization::GetACP() })
}
pub struct Reverse {
    service: Service,
    last: Instant,
}
#[cfg(test)]
pub fn invalidate_translations() {
    invalidate_routes(crate::online::Changes(511));
}

pub fn update_flags(flags: u32) {
    if let Ok(mut q) = QUEUE.lock() {
        let disabled = q.flags & !flags;
        if disabled & (2 | 8 | OBJECT_TEXT) != 0 { dynamic::clear_replay(); }
        if disabled & 2 != 0 { q.window = Default::default(); }
        if (q.flags ^ flags) & OBJECT_TEXT != 0 {
            materials::invalidate(flags);
        }
        observations::configure(flags);
        if disabled & crate::preferences::LEARNING != 0 { q.samples = Default::default(); }
        q.flags = flags;
        if flags == 0 {
            q.receipts = Default::default();
        }
        q.pending.retain(|job| disabled & job.kind.settings_bit() == 0);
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
        if mask & 2 != 0 { q.window = Default::default(); }
        if routes.outgoing() && (q.outgoing_path == 0 || q.outgoing_path & mask != 0) {
            OUTGOING_EPOCH.fetch_add(1, Ordering::AcqRel);
            q.outgoing = None;
            q.reply = None;
            q.preview = None;
        }
        if mask & (2 | 8 | Surface::Material.route()) != 0 { dynamic::clear_replay(); }
        if mask & 8 != 0 {
            EPOCH.fetch_add(1, Ordering::AcqRel);
            q.labels = Default::default();
        }
        if mask & 16 != 0 { DISPLAY_EPOCH.fetch_add(1, Ordering::AcqRel); }
        if mask & 32 != 0 { refresh_cef(); }
        if mask & Surface::Material.route() != 0 {
            materials::invalidate(q.flags);
        }
        if mask & (15 | Surface::Material.route()) != 0 {
            for row in &mut q.seen {
                if row.kind.route() & mask != 0 {
                    row.answer = None;
                }
            }
            q.ready.retain(|kind, _| kind.route() & mask == 0);
            q.ready_order.retain(|(kind, _)| kind.route() & mask == 0);
            q.pending.retain(|job| job.kind.route() & mask == 0);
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
            && !r.service.shared && r.service.ready && !r.service.busy()
            && r.last.elapsed() > Duration::from_secs(30)
    }) {
        *reverse = None;
    }
    let (draft, mut tasks, reset_dialog) = {
        let Ok(mut q) = QUEUE.lock() else { return };
        let now = Instant::now();
        q.receipts.expire(now);
        if q.revision != DRAFT.load(Ordering::Acquire) {
            q.outgoing = None;
            q.reply = None;
            q.preview = None;
        }
        let mut tasks = Vec::new();
        if svc.is_some() && q.next(now).is_some() {
            let drawing = dialog::DRAWING.load(Ordering::Acquire);
            for job in &q.pending {
                if drawing && job.kind == Surface::Dialog { continue; }
                if job.kind == Surface::Label && now.saturating_duration_since(job.born) < Duration::from_secs(2) {
                    continue;
                }
                let field = (job.kind == Surface::Dialog).then(|| q.window.field(&job.raw)
                    .unwrap_or(crate::contract::Field {
                        document: 0, role: crate::contract::Role::Body, row: 0, column: 0,
                    }));
                tasks.push((q.work(job), field));
            }
        }
        if q.outgoing.is_some() {
            crate::online::set_draft_context(q.revision, q.outgoing_path,
                (q.outgoing_path == 128).then(|| q.window.prompt(page)).flatten());
        }
        let draft_text = q.outgoing.clone();
        let draft_epoch = outgoing_epoch();
        let draft = draft_text.map(|text| outgoing::DraftRequest {
            text,
            revision: q.revision,
            epoch: draft_epoch,
            path: q.outgoing_path,
            command: q.command,
            local_preview: q.local_preview,
        });
        (draft, tasks, std::mem::take(&mut q.reset_dialog))
    };
    outgoing::tick_draft(mode, svc.as_deref(), root, reverse, draft);
    let Some(svc) = svc else { return };
    if reset_dialog { crate::memory::reset_dialog(); }
    if reset_dialog && let Some(path) = svc.paths.get_mut(&Surface::Dialog.route()) {
        path.reset_decoder();
    }
    // Put the shared context first, even when the response budget requires
    // splitting a long table. Keep the native order of ordinary fields.
    tasks.sort_by_key(|(_, field)| match field.map(|f| f.role) {
        Some(crate::contract::Role::Title) => 0,
        Some(crate::contract::Role::Header) => 1,
        Some(crate::contract::Role::Button) => 2,
        _ => 3,
    });
    dialog::render_window(page, svc, &mut tasks);
    for (task, field) in tasks {
        let surface = task.kind;
        if matches!(surface, Surface::Chat | Surface::Bubble | Surface::Utf8Bubble | Surface::Dialog) {
            let parsed;
            let doc = if let Some(view) = task.view.as_deref() {
                view
            } else if let Ok(value) = surface.document(&task.raw, page) {
                parsed = value;
                &parsed
            } else {
                publish(Output::Failed, task);
                continue;
            };
            use crate::language::Route;
            let output = match router.route_for(root, mode, doc, svc) {
                Route::Translate(worker) => {
                    if surface == Surface::Dialog {
                        worker.field = field;
                        run_surface(page, worker, task);
                        worker.field = None;
                        continue;
                    }
                    worker.fresh = surface != Surface::Chat;
                    let result = render(doc, worker, surface.route(), false);
                    worker.fresh = false;
                    result
                },
                Route::Original => Output::Failed,
                Route::RetryAt(deadline) => {
                    if let Ok(mut q) = QUEUE.lock()
                        && task.epoch == translation_epoch()
                    {
                        q.deliver(task, Ready::RetryAt(deadline));
                    }
                    continue;
                }
            };
            publish(output, task);
        } else {
            svc.field = field;
            run_surface(page, svc, task);
            svc.field = None;
        }
    }
}
pub fn labels_tick(page: Page, svc: Option<&mut Service>) {
    let Some(svc) = svc else { return };
    // The global scheduler already reserves time for labels. Within this
    // lane, keep the incremental pool moving even with constant visible work.
    background(page, svc, true);
    // Visit each visible ticket once within the existing scheduler budget.
    // A pending key does not prevent other labels joining the same request.
    let start = Instant::now();
    let tasks = QUEUE.lock().map(|q| {
        q.pending.iter().filter(|j| j.kind == Surface::Label
            && j.seen.elapsed() < Duration::from_millis(750))
            .map(|j| q.work(j)).collect::<Vec<_>>()
    }).unwrap_or_default();
    if tasks.is_empty() {
        background(page, svc, false);
    }
    for task in tasks {
        run_surface(page, svc, task);
        if start.elapsed() >= Duration::from_micros(250) { break; }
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
    run_surface(page, svc, Work { raw: key, kind: Surface::Label, epoch, pooled: true, view: None });
}
fn run_surface(page: Page, svc: &mut Service, task: Work) {
    if let Some(view) = task.view.as_deref() {
        publish(render(view, svc, task.kind.route(), false), task);
        return;
    }
    let result = match task.kind.document(&task.raw, page) {
        Ok(doc) if task.kind.is_label() || matches!(task.kind, Surface::Dialog | Surface::Material) => {
            render_dynamic(&doc, svc, task);
            return;
        }
        Ok(doc) => render(&doc, svc, task.kind.route(), false),
        Err(_) => Output::Failed,
    };
    publish(result, task);
}
fn render_dynamic(doc: &Document, engine: &mut impl crate::pipeline::Engine, task: Work) -> bool {
    if doc.raw().len() > dynamic::MAX_DYNAMIC || !doc.spans().any(|(kind, _)| kind == samp_text::Kind::Number) {
        return publish(render(doc, engine, task.kind.route(), false), task);
    }
    let mut capture = dynamic::Capture::new(engine);
    let result = render(doc, &mut capture, task.kind.route(), false);
    let epoch = task.epoch;
    capture.commit(task.kind, epoch);
    publish(result, task)
}
fn publish(result: Output, task: Work) -> bool {
    let Some(ready) = ready_output(result) else { return false };
    let valid = !matches!(ready, Ready::Styled(Output::Failed));
    QUEUE.lock().is_ok_and(|mut q| q.deliver(task, ready) && valid)
}

fn ready_output(result: Output) -> Option<Ready> {
    if matches!(result, Output::Pending | Output::Preview(_)) {
        return None;
    }
    Some(match result.tagged(0).filter(|v| v.len() < 8192) {
        None => Ready::Styled(Output::Failed),
        Some(_) if result.needs_base() => Ready::Styled(result),
        Some(text) => Ready::Text(text),
    })
}

#[cfg(test)]
#[path = "surfaces/tests.rs"]
pub(crate) mod tests;
