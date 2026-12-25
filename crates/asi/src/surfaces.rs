//! Only text that SA-MP is already drawing enters the bounded work queue.
//! No player objects, renderer pointers or dialog input buffers are retained.
use crate::service::Service;
use samp_text::{Document, Kind, Page};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Queue {
    flags: u32,
    ready: HashMap<Vec<u8>, Vec<u8>>,
    pending: VecDeque<Job>,
    ready_order: VecDeque<Vec<u8>>,
    outgoing: Option<String>,
    reply: Option<String>,
    preview: Option<String>,
}
#[derive(Clone)]
struct Job {
    raw: Vec<u8>,
    kind: i32,
    seen: Instant,
    born: Instant,
}
impl Queue {
    fn observe(&mut self, kind: i32, raw: &[u8], now: Instant) {
        if let Some(job) = self
            .pending
            .iter_mut()
            .find(|j| j.raw == raw && j.kind == kind)
        {
            job.seen = now;
            return;
        }
        if self.pending.len() >= 32 {
            let Some(i) = self.pending.iter().rposition(|j| j.kind > kind) else {
                return;
            };
            self.pending.remove(i);
        }
        let i = self
            .pending
            .iter()
            .position(|j| {
                j.kind > kind && now.saturating_duration_since(j.born) < Duration::from_secs(2)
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
        {
            if let Some(old) = self.pending.remove(i) {
                self.pending.push_front(old);
            }
        }
        self.pending.front().map(|j| j.raw.clone())
    }
    fn complete(&mut self, raw: Vec<u8>, value: Vec<u8>) {
        self.pending.retain(|j| j.raw != raw);
        if self.ready.len() >= 256
            && let Some(old) = self.ready_order.pop_front()
        {
            self.ready.remove(&old);
        }
        self.ready_order.push_back(raw.clone());
        self.ready.insert(raw, value);
    }
}
static QUEUE: LazyLock<Mutex<Queue>> = LazyLock::new(Default::default);

pub fn configure(flags: u32) {
    if let Ok(mut q) = QUEUE.lock() {
        *q = Queue {
            flags,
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
    let mut translated = None;
    if let Ok(mut q) = QUEUE.try_lock()
        && q.flags & kind as u32 != 0
    {
        if let Some(value) = q.ready.get(bytes) {
            if !value.is_empty() {
                translated = String::from_utf8(value.clone()).ok();
            }
        } else {
            q.observe(kind, bytes, Instant::now());
        }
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
    if data.is_empty() || data.len() >= cap as usize || data.contains(&0) {
        return 0;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(data.as_ptr(), out, data.len());
        *out.add(data.len()) = 0;
    }
    wide | data.len() as u32
}

pub(crate) fn translate(
    doc: &Document,
    svc: &mut Service,
    preview: Option<&mut String>,
) -> Option<String> {
    if doc.text().trim_start().starts_with('/') {
        return Some(doc.text().into());
    }
    if preview.is_none()
        && matches!(doc.spans().next(), Some((Kind::Color(_), _)))
        && let Some(runs) = crate::alignment::styled(doc, svc)
    {
        if runs.is_empty() {
            return None;
        }
        return Some(
            runs.into_iter()
                .map(|(c, s)| format!("{{{:06X}}}{}", c.unwrap_or(0xffffff), s))
                .collect(),
        );
    }
    let mut output = String::new();
    for (kind, part) in doc.spans() {
        if kind == Kind::Text && part.chars().any(char::is_alphabetic) {
            let key = part.trim();
            if !svc.cache.contains_key(key) {
                if let Some(temp) = preview {
                    if let Some(snapshot) = svc.draft(key) {
                        output.push_str(&part[..part.len() - part.trim_start().len()]);
                        output.push_str(&snapshot);
                    }
                    *temp = output;
                } else {
                    svc.request(key);
                }
                return None;
            }
            let value = svc.cache.get(key)?;
            output.push_str(&part[..part.len() - part.trim_start().len()]);
            output.push_str(value);
            output.push_str(&part[part.trim_end().len()..]);
        } else {
            output.push_str(part);
        }
    }
    Some(output)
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
        q.ready.clear();
        q.ready_order.clear();
        q.pending.clear();
        q.preview = None;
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
    let (draft, task) = {
        let Ok(mut q) = QUEUE.lock() else {
            return;
        };
        let now = Instant::now();
        let mut work = q.next(now);
        if q.pending.front().is_some_and(|job| {
            job.kind == 8 && now.saturating_duration_since(job.born) < Duration::from_secs(2)
        }) {
            work = None;
        }
        let category = q.pending.front().map(|j| j.kind).unwrap_or_default();
        (q.outgoing.clone(), work.map(|w| (w, category)))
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
            let result = translate(&doc, &mut rev.service, Some(&mut partial))?;
            if doc
                .spans()
                .any(|(k, t)| k == Kind::Text && rev.service.failed.contains(t.trim()))
            {
                return Some(String::new());
            }
            Some(if page.encode_chat(&result, 1024).is_ok() {
                result
            } else {
                String::new()
            })
        })();
        if answer.is_none()
            && !partial.trim().is_empty()
            && let Ok(mut q) = QUEUE.lock()
            && q.outgoing.as_ref() == Some(&value)
        {
            q.preview = Some(partial);
        }
        if let Some(result) = answer
            && let Ok(mut q) = QUEUE.lock()
            && q.outgoing.as_ref() == Some(&value)
        {
            q.reply = Some(result);
            q.outgoing = None;
        }
    }
    if let Some((task, surface)) = task {
        run_surface(page, svc, task, surface)
    }
}
pub fn after_chat(page: Page, svc: Option<&mut Service>) {
    let Some(svc) = svc else { return };
    let task = QUEUE.lock().ok().and_then(|q| {
        q.pending
            .front()
            .filter(|j| j.kind == 8)
            .map(|j| j.raw.clone())
    });
    if let Some(task) = task {
        run_surface(page, svc, task, 8);
    }
}
fn run_surface(page: Page, svc: &mut Service, task: Vec<u8>, surface: i32) {
    let result = if let Ok(doc) = Document::new(&task, page, &[]) {
        svc.structure.observe(surface as u8, &doc);
        let Some(translated) = translate(&doc, svc, None) else {
            return;
        };
        translated.into_bytes()
    } else {
        Vec::new()
    };
    if let Ok(mut q) = QUEUE.lock() {
        q.complete(task, result);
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
mod tests {
    use super::*;
    #[test]
    fn aging_promotes_visible_labels() {
        let mut q = Queue::default();
        let start = Instant::now();
        q.observe(8, b"old", start);
        for n in 1..=5 {
            let now = start + Duration::from_millis(n * 500);
            q.observe(8, b"old", now);
            q.observe(2, b"dialog", now);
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
    fn visible_work_and_eviction() {
        let mut q = Queue::default();
        let now = Instant::now();
        for n in 0..32 {
            q.observe(8, &[n], now);
        }
        q.observe(4, b"speech", now);
        let later = now + Duration::from_millis(500);
        q.observe(2, b"dialog", later);
        q.observe(4, b"speech", later);
        assert_eq!(q.pending.len(), 32);
        assert_eq!(q.next(later).unwrap(), b"dialog");
        q.complete(b"speech".to_vec(), vec![]);
        assert_eq!(q.next(later).unwrap(), b"dialog");
        q.complete(b"dialog".to_vec(), vec![]);
        assert!(q.next(now + Duration::from_secs(1)).is_none());
        for i in 0u32..256 {
            q.complete(i.to_le_bytes().to_vec(), vec![1]);
        }
        assert_eq!(q.ready.len(), 256);
        assert!(!q.ready.contains_key(b"speech".as_slice()));
        assert!(q.ready.contains_key(0u32.to_le_bytes().as_slice()));
    }
    #[test]
    fn opt_in_and_input_validation() {
        configure(4);
        let v = b"taxi";
        let mut out = [0u8; 32];
        unsafe {
            assert_eq!(surface_text(0, 8, v.as_ptr(), 4, out.as_mut_ptr(), 32), 0);
            assert!(QUEUE.lock().unwrap().pending.is_empty());
            for _ in 0..10 {
                surface_text(0, 4, v.as_ptr(), 4, out.as_mut_ptr(), 32);
            }
            assert_eq!(QUEUE.lock().unwrap().pending.len(), 1);
            assert!(outgoing(b"Taxi".as_ptr(), 4));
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
