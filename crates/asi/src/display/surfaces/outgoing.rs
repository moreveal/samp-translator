//! Draft requests and the native editor's encoding and reply status boundary.
use super::*;

pub(super) struct DraftRequest {
    pub(super) text: String,
    pub(super) revision: u32,
    pub(super) epoch: u32,
    pub(super) path: u16,
    pub(super) command: Option<crate::contract::CommandBudget>,
    pub(super) local_preview: bool,
}

pub(super) fn tick_draft(
    mode: usize,
    svc: Option<&Service>,
    root: &Path,
    reverse: &mut Option<Reverse>,
    draft: Option<DraftRequest>,
) {
    if draft.is_none() && reverse.as_mut().is_some_and(|r| !r.service.poll()) {
        *reverse = None;
    }
    if let Some(DraftRequest { text: value, revision, epoch: draft_epoch, path, command, local_preview }) = draft {
        let mut partial = String::new();
        let answer = (|| {
            if reverse.is_none() && let Some(svc) = svc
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
            let mut can_fit = false;
            if !local_preview && path == 64 {
                crate::online::prepare_path(&mut rev.service, path);
                can_fit = if let Some(worker) = rev.service.paths.get_mut(&path) {
                    worker.command_budget(command)
                } else {
                    rev.service.command_budget(command)
                };
            }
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
            // A retry is still bound to the same explicit editor action.
            // Never trim generated text or submit a command more than once.
            if can_fit && let Some(mut budget) = command
                && !budget.compact
                && let Some(page) = Page::from_id(budget.page)
                && page.encode_chat(&result, budget.bytes) == Err(samp_text::Error::TooLong)
            {
                if let Ok(mut q) = QUEUE.lock()
                    && q.revision == revision && revision == DRAFT.load(Ordering::Acquire)
                    && draft_epoch == outgoing_epoch() && q.outgoing.as_ref() == Some(&value)
                {
                    budget.compact = true;
                    q.command = Some(budget);
                }
                return None;
            }
            // Both the local preview and the provider answer go to a Unicode
            // editor. Only a native submission needs the server's encoding.
            Some(if Page::Utf8.encode_chat(&result, 4095).is_ok() {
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
}

// Status values shared with DraftResult in the native editor.
const DRAFT_FAILED: i32 = -1;
const DRAFT_PENDING: i32 = 0;
const DRAFT_FINAL: i32 = 1;
const DRAFT_PREVIEW: i32 = 2;

#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn outgoing_route(text:*const u8,n:u32,dialog:bool)->bool{
 unsafe { enqueue_outgoing(text, n, dialog, false, None) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn outgoing_preview(text: *const u8, n: u32, dialog: bool) -> bool {
    unsafe { enqueue_outgoing(text, n, dialog, true, None) }
}
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn outgoing(text:*const u8,n:u32)->bool{
 unsafe { enqueue_outgoing(text, n, false, false, None) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn outgoing_command(raw: *const u8, len: u32, body: u32, page: u32) -> bool {
    if raw.is_null() || body == 0 || body >= len || len > 4096 { return false; }
    let Some(&codec) = Page::ALL.get(page as usize) else { return false };
    let Ok(prefix) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(raw, body as usize) })
        else { return false };
    let budget = codec.encode_display(prefix, 127).ok().map(|bytes| crate::contract::CommandBudget {
        bytes: 128 - bytes.len(), page: codec.windows_id(), compact: false,
    });
    unsafe { enqueue_outgoing(raw.add(body as usize), len - body, false, false, budget) }
}

unsafe fn enqueue_outgoing(text: *const u8, n: u32, dialog: bool, local_preview: bool,
    command: Option<crate::contract::CommandBudget>) -> bool {
    if text.is_null() || n == 0 || n > 4096 {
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
    q.command = command;
    q.outgoing = Some(value.to_string());
    q.reply = None;
    q.preview = None;
    true
}
#[unsafe(no_mangle)]
pub(super) unsafe extern "C" fn outgoing_result(out: *mut u8, cap: u32) -> i32 {
    let Ok(q) = QUEUE.try_lock() else {
        return DRAFT_PENDING;
    };
    if q.revision != DRAFT.load(Ordering::Acquire) {
        return DRAFT_PENDING;
    }
    let Some(reply) = q.reply.as_ref().or(q.preview.as_ref()) else {
        return DRAFT_PENDING;
    };
    if reply.is_empty() || out.is_null() || reply.len() >= cap as usize {
        return DRAFT_FAILED;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(reply.as_ptr(), out, reply.len());
        *out.add(reply.len()) = 0;
    }
    if q.reply.is_some() { DRAFT_FINAL } else { DRAFT_PREVIEW }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn decode_reply(page: u32, raw: *const u8, len: u32, out: *mut u8) -> u32 {
    let Some(&codec) = Page::ALL.get(page as usize) else {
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

const UNREPRESENTABLE: i32 = -4;

// Prefer the current page even when both can encode the text. Only a
// repertoire mismatch can select the detector's corroborated alternative.
fn wire_page(page: Page, alternative: i32, text: &str) -> Page {
    if let Some(&other) = Page::ALL.get(alternative as usize)
        && page.encode_chat(text, usize::MAX) == Err(samp_text::Error::Unrepresentable)
        && other.encode_chat(text, usize::MAX).is_ok()
    {
        return other;
    }
    page
}

#[test]
fn draft_page_changes_only_for_a_lossless_translation() {
    use Page::{Cp1252, Cp1257};
    let alternative = Cp1252 as i32;
    assert_eq!(wire_page(Cp1257, alternative, "Gav"), Cp1257);
    assert_eq!(wire_page(Cp1257, alternative, "¿Dónde?"), Cp1252);
    assert_eq!(wire_page(Cp1257, alternative, "¿Dónde está Иван?"), Cp1257);
    assert_eq!(wire_page(Cp1257, alternative, "/cmd ¿Dónde?"), Cp1257);
    let mut bytes = [0xac; 129];
    for (text, prefix, alt, expected) in [
        ("/ask ¿Dónde?", "/ask ", -1, UNREPRESENTABLE),
        ("/ž ¿Dónde?", "/ž ", alternative, UNREPRESENTABLE),
        ("/ask /otra", "/ask ", alternative, -1),
        ("/ask ¿Dónde?\n", "/ask ", alternative, -1),
    ] {
        let n = unsafe {
            encode_command_draft(
                Cp1257 as u32, text.as_ptr(), text.len() as u32, prefix.len() as u32,
                bytes.as_mut_ptr(), alt,
            )
        };
        assert_eq!(n, expected);
        assert!(bytes.iter().all(|&b| b == 0xac));
    }
}

/// The editor has already compared the prefix to the current authored line.
/// A command must fit a single submit, including the verb and all separators.
#[unsafe(no_mangle)]
unsafe extern "C" fn encode_command_draft(
    page: u32,
    raw: *const u8,
    len: u32,
    body: u32,
    bytes: *mut u8,
    alternative: i32,
) -> i32 {
    if raw.is_null() || bytes.is_null() || len > 4095 || body == 0 || body >= len {
        return -1;
    }
    let Some(&page) = Page::ALL.get(page as usize) else { return -1 };
    let Ok(value) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(raw, len as usize) })
    else { return -1 };
    let Some((prefix, text)) = value.split_at_checked(body as usize) else { return -1 };
    let verb = prefix.trim_matches(' ');
    if !prefix.ends_with(' ') || !verb.starts_with('/') || verb.len() < 2
        || verb.chars().any(|c| c.is_whitespace() || c.is_control())
        || text.trim().is_empty()
    {
        return -1;
    }
    // An alternate encoding must never change the authored command bytes.
    let page = if prefix.is_ascii() { wire_page(page, alternative, text) } else { page };
    match page.encode_chat(text, usize::MAX) {
        Ok(_) => {}
        Err(samp_text::Error::Unrepresentable) => return UNREPRESENTABLE,
        Err(_) => return -1,
    }
    let encoded = match page.encode_display(value, 128) {
        Ok(bytes) => bytes,
        Err(samp_text::Error::TooLong) => return -3,
        Err(_) => return -1,
    };
    unsafe {
        std::ptr::copy_nonoverlapping(encoded.as_ptr(), bytes, encoded.len());
        *bytes.add(encoded.len()) = 0;
    }
    encoded.len() as i32
}

#[test]
fn command_draft_keeps_the_prefix_inside_the_wire_limit() {
    let mut buffer = [0xac; 130];
    let mut encode = |page, value: &str, body| {
        buffer.fill(0xac);
        let n = unsafe {
            encode_command_draft(page, value.as_ptr(), value.len() as u32, body, buffer.as_mut_ptr(), -1)
        };
        if n > 0 {
            assert_eq!(buffer[n as usize], 0);
            assert_eq!(buffer[n as usize + 1], 0xac);
            let decoded = Page::ALL[page as usize].decode(&buffer[..n as usize]).unwrap();
            assert_eq!(decoded, value);
        } else {
            assert!(buffer.iter().all(|&b| b == 0xac));
        }
        n
    };
    assert_eq!(encode(0, " /MiX  152 Привет", 7), 17);
    assert_eq!(encode(0, &format!("/do {}", "я".repeat(124)), 4), 128);
    assert_eq!(encode(0, &format!("/do {}", "я".repeat(125)), 4), -3);
    assert_eq!(encode(3, &format!("/do {}", "я".repeat(62)), 4), 128);
    assert_eq!(encode(3, &format!("/do {}", "я".repeat(63)), 4), -3);
    for (line, body) in [
        ("chat /pay", 5), ("/pay /other", 5), ("/cmd x\nnext", 5),
        ("/cmd ", 5), ("/a b text", 5), ("/cmd text", 3), ("/字 text", 2),
    ] {
        assert_eq!(encode(3, line, body), -1);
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
    alternative: i32,
) -> i32 {
    if raw.is_null() || bytes.is_null() || rest.is_null() || len == 0 || len > 4095 {
        return -1;
    }
    let Some(&page) = Page::ALL.get(page as usize) else {
        return -1;
    };
    let Ok(value) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(raw, len as usize) })
    else {
        return -1;
    };
    let page = wire_page(page, alternative, value);
    let parts = match samp_text::chat_parts(page, value, 128) {
        Ok(parts) => parts,
        Err(samp_text::Error::Unrepresentable) => return UNREPRESENTABLE,
        Err(_) => return -1,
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

#[test]
fn command_budget_tracks_prefix_and_retries_once_for_the_same_revision() {
    use crate::contract::{Batch, BatchResult, Reply};
    let _guard = super::tests::FIXTURE.lock().unwrap();
    configure(256, 3);
    let (service, requests, replies) = crate::service::tests::ready_llm(64);
    let mut reverse = Some(Reverse::shared(service));
    let value = "/b Hello";
    assert!(unsafe { outgoing_command(value.as_ptr(), value.len() as u32, 3, 3) });
    let mut advance = || {
        let q = QUEUE.lock().unwrap();
        let request = DraftRequest {
            text: q.outgoing.clone().unwrap(),
            revision: q.revision,
            epoch: outgoing_epoch(),
            path: q.outgoing_path,
            command: q.command,
            local_preview: false,
        };
        drop(q);
        tick_draft(1, None, Path::new(""), &mut reverse, Some(request));
    };
    for compact in [false, true] {
        advance();
        let job: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        let budget = job.command.unwrap();
        assert_eq!((budget.bytes, budget.page, budget.compact), (125, 65001, compact));
        assert_eq!(job.items, ["Hello"]);
        let text = if compact { "Привет".to_owned() } else { "я".repeat(63) };
        let report = BatchResult { fields: None, commands: vec![], id: job.id, replies: vec![Reply { status: 2, text, ..Default::default() }] };
        replies.send(serde_json::to_string(&report).unwrap()).unwrap();
        advance();
    }
    assert!(requests.try_recv().is_err());
    assert_eq!(QUEUE.lock().unwrap().reply.as_deref(), Some("Привет"));
    configure(0, 0);
}
