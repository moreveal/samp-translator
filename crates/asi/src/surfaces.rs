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
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
enum Surface {
    Chat = 1,
    Dialog = 2,
    Bubble = 4,
    Label = 8,
}

impl Surface {
    // Feature bits do not define scheduling order. A long visible history
    // must not evict an active dialog from the foreground queue.
    fn priority(self) -> u8 {
        match self {
            Self::Dialog => 0,
            Self::Chat => 1,
            Self::Bubble => 2,
            Self::Label => 3,
        }
    }
}

// Clearing the editor must never wait for the worker queue.
static DRAFT: AtomicU32 = AtomicU32::new(0);
#[unsafe(no_mangle)]
extern "C" fn cancel_draft() {
    DRAFT.fetch_add(1, Ordering::AcqRel);
}

static EPOCH: AtomicU32 = AtomicU32::new(1);
#[unsafe(no_mangle)]
extern "C" fn translation_epoch() -> u32 {
    EPOCH.load(Ordering::Acquire)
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
    ready: HashMap<Surface, HashMap<Vec<u8>, Ready>>,
    pending: VecDeque<Job>,
    ready_order: VecDeque<(Surface, Vec<u8>)>,
    outgoing: Option<String>,
    reply: Option<String>,
    preview: Option<String>,
}
#[derive(Clone)]
struct Job {
    raw: Vec<u8>,
    kind: Surface,
    seen: Instant,
    born: Instant,
}
impl Queue {
    fn observe(&mut self, kind: Surface, raw: &[u8], now: Instant) {
        if let Some(job) = self
            .pending
            .iter_mut()
            .find(|j| j.kind == kind && j.raw.first() == raw.first() && j.raw == raw)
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
            let Some(i) = self.pending.iter().rposition(|j| {
                j.kind.priority() > kind.priority()
                    && now.saturating_duration_since(j.born) < Duration::from_secs(2)
            }) else {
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
                raw: raw.to_vec(),
                kind,
                seen: now,
                born: now,
            },
        );
    }
    fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        self.pending
            .retain(|j| now.duration_since(j.seen) < Duration::from_millis(750));
        if let Some((i, _)) = self
            .pending
            .iter()
            .enumerate()
            .filter(|(_, job)| now.saturating_duration_since(job.born) >= Duration::from_secs(2))
            .min_by_key(|(_, job)| job.born)
            && let Some(old) = self.pending.remove(i)
        {
            self.pending.push_front(old);
        }
        self.pending.front().map(|j| j.raw.clone())
    }
    fn sample(&mut self, id: usize, raw: Option<&[u8]>) {
        if let Some(old) = self.labels.update(id, raw) {
            self.pending
                .retain(|j| j.kind != Surface::Label || j.raw.as_slice() != old.as_ref());
        }
        // Visible text may have finished before the first incremental sweep.
        if let Some(key) = raw
            && let Some(value) = self
                .ready
                .get_mut(&Surface::Label)
                .and_then(|c| c.remove(key))
        {
            self.ready_order
                .retain(|(kind, v)| *kind != Surface::Label || v != key);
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
        if self.flags & kind as u32 == 0 {
            return None;
        }
        match self.result(kind, bytes) {
            Some(Ready::Text(value)) => return Some(value.clone()),
            Some(Ready::Styled(value)) => return value.tagged(base),
            Some(Ready::RetryAt(deadline)) if Instant::now() < *deadline => return None,
            _ => {}
        }
        self.observe(kind, bytes, Instant::now());
        None
    }
    fn complete(&mut self, kind: Surface, raw: Vec<u8>, value: Ready) {
        self.pending.retain(|j| j.kind != kind || j.raw != raw);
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
    let _ = label_slice(pool, cursor, |id, raw| batch.push((id, raw)));
    if let Ok(mut q) = QUEUE.try_lock()
        && epoch == translation_epoch()
    {
        for (id, raw) in batch {
            q.sample(id, raw.as_deref());
        }
        q.labels.advance(BATCH);
    }
}

pub fn configure(flags: u32, page: u32) {
    if let Ok(mut q) = QUEUE.lock() {
        EPOCH.fetch_add(1, Ordering::AcqRel);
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
    // DXUT needs a ready UTF-8 result so it can measure before replacing the native call.
    let ready_only = kind == 0x102;
    let kind = match kind {
        2 | 0x102 => Surface::Dialog,
        4 => Surface::Bubble,
        8 => Surface::Label,
        _ => return 0,
    };
    let translated = QUEUE
        .try_lock()
        .ok()
        .filter(|q| q.page == page)
        .and_then(|mut q| q.presentation(kind, bytes, base));
    if ready_only {
        return translated.map_or(0, |text| unsafe { write_display(text.as_bytes(), out, cap) });
    }
    if translated.is_none() && (Some(codec) == local || bytes.is_ascii()) {
        return 0;
    }
    let Some(text) = translated.or_else(|| codec.decode(bytes).ok()) else {
        return 0;
    };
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
unsafe extern "C" fn outgoing(text: *const u8, n: u32) -> bool {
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
pub fn invalidate_translations() {
    if let Ok(mut q) = QUEUE.lock() {
        EPOCH.fetch_add(1, Ordering::AcqRel);
        *q = Queue {
            flags: q.flags,
            page: q.page,
            ..Default::default()
        };
    }
}
impl Reverse {
    #[cfg(test)]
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
    let Some(svc) = svc else {
        *reverse = None;
        if let Ok(mut q) = QUEUE.try_lock()
            && q.outgoing.take().is_some()
        {
            q.reply = Some(String::new());
        }
        return;
    };
    if reverse.as_ref().is_some_and(|r| {
        !r.service.shared && r.service.ready && r.last.elapsed() > Duration::from_secs(30)
    }) {
        *reverse = None;
    }
    let (draft, task, revision, epoch) = {
        let Ok(mut q) = QUEUE.lock() else {
            return;
        };
        let now = Instant::now();
        if q.revision != DRAFT.load(Ordering::Acquire) {
            q.outgoing = None;
            q.reply = None;
            q.preview = None;
        }
        let mut work = q.next(now);
        if q.pending.front().is_some_and(|job| {
            job.kind == Surface::Label
                && now.saturating_duration_since(job.born) < Duration::from_secs(2)
        }) {
            work = None;
        }
        let task = work
            .zip(q.pending.front().map(|j| j.kind))
            .map(|(raw, kind)| {
                let ticket = if kind == Surface::Label {
                    q.labels.ticket(&raw)
                } else {
                    None
                };
                (raw, kind, ticket)
            });
        (q.outgoing.clone(), task, q.revision, translation_epoch())
    };
    if draft.is_none() && reverse.as_mut().is_some_and(|r| !r.service.poll()) {
        *reverse = None;
    }
    if let Some(value) = draft {
        let mut partial = String::new();
        let answer = (|| {
            if reverse.is_none() && !svc.shared {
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
            let result = match render(&doc, &mut rev.service, 0, true) {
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
            && epoch == translation_epoch()
            && revision == q.revision
            && revision == DRAFT.load(Ordering::Acquire)
            && q.outgoing.as_ref() == Some(&value)
        {
            q.preview = Some(partial);
        }
        if let Some(result) = answer
            && let Ok(mut q) = QUEUE.lock()
            && epoch == translation_epoch()
            && revision == q.revision
            && revision == DRAFT.load(Ordering::Acquire)
            && q.outgoing.as_ref() == Some(&value)
        {
            q.reply = Some(result);
            q.outgoing = None;
        }
    }
    // Give the pool a turn before foreground work even under continuous chat.
    background(page, svc, true);
    if let Some((task, surface, ticket)) = task {
        let codec = if surface == Surface::Chat {
            Page::Utf8
        } else {
            page
        };
        if matches!(surface, Surface::Chat | Surface::Bubble)
            && let Ok(doc) = Document::new(&task, codec, &[])
        {
            use crate::language::Route;
            let output = match router.route_for(root, mode, &doc, svc) {
                Route::Translate(worker) => render(&doc, worker, surface as u8, false),
                Route::Original => Output::Failed,
                Route::RetryAt(deadline) => {
                    if let Ok(mut q) = QUEUE.lock()
                        && epoch == translation_epoch()
                    {
                        q.complete(surface, task, Ready::RetryAt(deadline));
                    }
                    return;
                }
            };
            publish(output, task, surface, epoch, None);
        } else {
            run_surface(codec, svc, task, surface, epoch, ticket.as_ref())
        }
    }
}
pub fn after_chat(page: Page, svc: Option<&mut Service>) {
    let Some(svc) = svc else { return };
    let task = QUEUE.lock().ok().and_then(|q| {
        q.pending
            .front()
            .filter(|j| j.kind == Surface::Label)
            .map(|j| (j.raw.clone(), q.labels.ticket(&j.raw), translation_epoch()))
    });
    if let Some((task, ticket, epoch)) = task {
        run_surface(page, svc, task, Surface::Label, epoch, ticket.as_ref());
    } else {
        background(page, svc, false);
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
    run_surface(page, svc, key.to_vec(), Surface::Label, epoch, Some(&key));
}
fn run_surface(
    page: Page,
    svc: &mut Service,
    task: Vec<u8>,
    surface: Surface,
    epoch: u32,
    ticket: Option<&std::sync::Arc<[u8]>>,
) {
    let result = match Document::new(&task, page, &[]) {
        Ok(doc) => render(&doc, svc, surface as u8, false),
        Err(_) => Output::Failed,
    };
    publish(result, task, surface, epoch, ticket);
}
fn publish(
    result: Output,
    task: Vec<u8>,
    surface: Surface,
    epoch: u32,
    ticket: Option<&std::sync::Arc<[u8]>>,
) {
    if matches!(result, Output::Pending | Output::Preview(_)) {
        return;
    }
    let ready = match result.tagged(0).filter(|v| v.len() < 8192) {
        None => Ready::Styled(Output::Failed),
        Some(_) if result.needs_base() => Ready::Styled(result),
        Some(text) => Ready::Text(text),
    };
    if let Ok(mut q) = QUEUE.lock()
        && epoch == translation_epoch()
    {
        if surface != Surface::Label {
            q.complete(surface, task, ready);
            return;
        }
        match q.labels.complete(&task, ticket, ready) {
            Ok(()) => q.pending.retain(|j| j.kind != surface || j.raw != task),
            Err(value) if ticket.is_none() => q.complete(surface, task, value),
            Err(_) => {}
        }
    }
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
        let epoch = translation_epoch();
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
        publish(value(), body.to_vec(), Surface::Chat, epoch, None);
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
        publish(value(), body.to_vec(), Surface::Chat, epoch, None);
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
        {
            let mut q = QUEUE.lock().unwrap();
            for (id, text) in lines.iter().enumerate() {
                q.sample(id, Some(text.as_bytes()));
            }
        }
        let cold = Instant::now();
        while !service.ready {
            assert!(service.poll() && cold.elapsed().as_secs() < 180);
            std::thread::sleep(Duration::from_millis(5));
        }
        let start = Instant::now();
        let mut visible_at = None;
        let mut chat = 40;
        let mut chat_since = start;
        let mut chat_times = Vec::new();
        let mut tick_times = Vec::new();
        let mut completions = Vec::new();
        loop {
            let now = Instant::now();
            assert!(service.poll() && start.elapsed().as_secs() < 60);
            if visible_at.is_none() {
                QUEUE.lock().unwrap().observe(Surface::Label, visible, now);
            }
            tick(
                Page::Utf8,
                mode,
                Some(&mut service),
                &root,
                &mut reverse,
                &mut router,
            );
            if chat < strings.len() {
                let key = strings[chat];
                service.request(key);
                if service.cache.contains_key(key) {
                    chat_times.push(chat_since.elapsed().as_micros());
                    chat_since = Instant::now();
                    chat += 1;
                }
            }
            after_chat(Page::Utf8, Some(&mut service));
            tick_times.push(now.elapsed().as_micros());
            let q = QUEUE.lock().unwrap();
            if q.labels.get(visible).is_some() {
                visible_at.get_or_insert(start.elapsed());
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
            "40 labels and 20 chat messages: first={}ms visible={}ms last={}ms worker completions={before}",
            completions[0].as_millis(),
            visible_at.unwrap().as_millis(),
            completions.last().unwrap().as_millis()
        );
        assert!(visible_at.unwrap() < *completions.last().unwrap());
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
                result,
                if n < 4 {
                    b"dialog".as_slice()
                } else {
                    b"old".as_slice()
                }
            );
        }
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
        assert_eq!(q.next(later).unwrap(), b"new");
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
    fn subscribers_expire_independently() {
        let mut q = Queue::default();
        let now = Instant::now();
        q.observe(Surface::Bubble, b"same", now);
        q.observe(Surface::Label, b"same", now + Duration::from_millis(600));
        assert_eq!(q.next(now + Duration::from_millis(800)).unwrap(), b"same");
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
        assert_eq!(q.next(later).unwrap(), b"dialog");
        q.complete(
            Surface::Bubble,
            b"speech".to_vec(),
            Ready::Text(String::new()),
        );
        assert_eq!(q.next(later).unwrap(), b"dialog");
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
