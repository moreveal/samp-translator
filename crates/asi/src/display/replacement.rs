//! A replacement renderer can consume CChat entries without filling its array.
//! Observe the two SDK producers, never the renderer or its private history.
use crate::client::{ChatSource, Row};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{
    Mutex,
    atomic::{AtomicPtr, Ordering},
};

static PLAYER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static MESSAGE: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static KEEP_HISTORY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HISTORY: History = History(Mutex::new(VecDeque::new()));

struct History(Mutex<VecDeque<Row>>);

impl History {
    fn append(&self, body: &[u8], prefix: &[u8], color: u32, prefix_color: u32) {
        if body.is_empty() || body.len() > 512 || prefix.len() > 128 {
            return;
        }
        let Ok(mut rows) = self.0.lock() else { return };
        let stamp = rows.back().map_or(1, |r| r.stamp.wrapping_add(1));
        if rows.len() == 100 {
            rows.pop_front();
        }
        rows.push_back(Row {
            slot: 0,
            stamp,
            body: body.to_vec(),
            prefix: prefix.to_vec(),
            color,
            prefix_color,
        });
    }
    fn clear(&self) {
        if let Ok(mut rows) = self.0.lock() {
            rows.clear();
        }
    }
}

impl ChatSource for History {
    fn rows(&self, _: usize) -> Option<Vec<Row>> {
        let rows = self.0.lock().ok()?;
        Some(
            rows.iter()
                .enumerate()
                .map(|(i, r)| Row {
                    slot: (100 - rows.len() + i) as u32,
                    ..r.clone()
                })
                .collect(),
        )
    }
}

pub fn reset() {
    HISTORY.clear();
}

pub fn snapshot(source: &impl ChatSource, mode: usize, demo: bool) -> (Vec<Row>, bool) {
    if demo {
        return (source.rows(mode).unwrap_or_default(), false);
    }
    if let Some((rows, hidden)) = source.presentation_rows(mode)
        && !rows.is_empty()
    {
        return (rows, hidden);
    }
    // A publisher is independent of the window. An unreadable window
    // alone is insufficient: require an actual SDK delivery, then a draw.
    let delivered = HISTORY.rows(mode).unwrap_or_default();
    let pending = !delivered.is_empty();
    (delivered, pending)
}

pub fn bind(player: *mut c_void, message: *mut c_void, keep_history: bool) {
    KEEP_HISTORY.store(keep_history, Ordering::Release);
    PLAYER.store(player, Ordering::Release);
    MESSAGE.store(message, Ordering::Release);
}

pub fn observer(i: usize) -> *mut c_void {
    if i == 11 {
        player as *mut c_void
    } else {
        message as *mut c_void
    }
}

// SDK arguments are borrowed NUL-terminated strings valid through the call.
// Bound the copy and skip oversized fields without truncating multibyte text.
unsafe fn capture(prefix: *const u8, text: *const u8, color: u32, prefix_color: u32) {
    unsafe fn field<'a>(p: *const u8, max: usize) -> Option<&'a [u8]> {
        if p.is_null() {
            return Some(&[]);
        }
        for n in 0..=max {
            if unsafe { *p.add(n) } == 0 {
                return Some(unsafe { std::slice::from_raw_parts(p, n) });
            }
        }
        None
    }
    if let (Some(body), Some(prefix)) = unsafe { (field(text, 512), field(prefix, 128)) } {
        crate::surfaces::observations::server_chat(body);
        if KEEP_HISTORY.load(Ordering::Acquire) {
            HISTORY.append(body, prefix, color, prefix_color);
        }
    }
}

type Player = unsafe extern "thiscall" fn(*mut c_void, *const u8, u32, *const u8);
type Message = unsafe extern "thiscall" fn(*mut c_void, u32, *const u8);

unsafe extern "thiscall" fn player(
    chat: *mut c_void,
    prefix: *const u8,
    color: u32,
    text: *const u8,
) {
    unsafe {
        let next: Player = std::mem::transmute(PLAYER.load(Ordering::Acquire));
        capture(prefix, text, 0xffffffff, color);
        next(chat, prefix, color, text);
    }
}
unsafe extern "thiscall" fn message(chat: *mut c_void, color: u32, text: *const u8) {
    unsafe {
        let next: Message = std::mem::transmute(MESSAGE.load(Ordering::Acquire));
        capture(std::ptr::null(), text, color, 0);
        next(chat, color, text);
    }
}

#[test]
fn bounded_originals_survive_route_changes() {
    let source = History(Mutex::new(VecDeque::new()));
    for i in 0..105 {
        source.append(b"{ffaa00}100%", b"prefix", i, 42);
    }
    source.append(&[1; 513], &[], 0, 0);
    let rows = source.rows(1).unwrap();
    assert_eq!(rows.len(), 100);
    assert_eq!(rows[0].color, 5);
    assert_eq!(rows[99].slot, 99);
    assert_eq!(rows[99].prefix, b"prefix");
    assert_eq!(rows[99].body, b"{ffaa00}100%");
    assert_eq!(source.rows(2).unwrap(), rows);
    source.clear();
    assert!(source.rows(2).unwrap().is_empty());
}

// Run alongside client_layout, which also owns the process-wide continuations.
#[cfg(test)]
pub fn verify_delivery() {
    use std::sync::atomic::AtomicU32;
    static CALLED: AtomicU32 = AtomicU32::new(0);
    unsafe extern "thiscall" fn receive_player(_: *mut c_void, _: *const u8, c: u32, _: *const u8) {
        CALLED.fetch_add(c, Ordering::Relaxed);
    }
    unsafe extern "thiscall" fn receive_message(_: *mut c_void, c: u32, _: *const u8) {
        CALLED.fetch_add(c, Ordering::Relaxed);
    }
    bind(
        receive_player as *mut c_void,
        receive_message as *mut c_void,
        true,
    );
    let native = History(Mutex::new(VecDeque::new()));
    let mut text = *b"Example\0";
    unsafe {
        player(
            std::ptr::null_mut(),
            c"Player".as_ptr().cast(),
            1,
            text.as_ptr(),
        );
        message(std::ptr::null_mut(), 10, c"Message".as_ptr().cast());
    }
    text.fill(0);
    assert_eq!(CALLED.load(Ordering::Relaxed), 11);
    let (rows, external) = snapshot(&native, 1, false);
    assert!(external);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].prefix, b"Player");
    assert_eq!(rows[0].body, b"Example");
    assert_eq!(rows[1].body, b"Message");
    assert_eq!(snapshot(&native, 2, false).0, rows);
    struct NoWindow;
    impl ChatSource for NoWindow {
        fn rows(&self, _: usize) -> Option<Vec<Row>> { None }
    }
    assert_eq!(snapshot(&NoWindow, 1, false), (rows.clone(), true));
    assert_eq!(snapshot(&NoWindow, 1, true), (Vec::new(), false));
    native.append(b"Native", &[], 0, 0);
    assert_eq!(
        snapshot(&native, 1, false),
        (native.rows(1).unwrap(), false)
    );
    reset();
    native.clear();
    assert_eq!(snapshot(&native, 1, false), (Vec::new(), false));
    bind(std::ptr::null_mut(), std::ptr::null_mut(), false);
}
