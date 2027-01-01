use super::transport::{executable, readable};
use std::{
    mem, ptr,
    sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
    fn GetCurrentProcessId() -> u32;
}
#[repr(C)]
struct Base {
    size: usize,
    add: unsafe extern "stdcall" fn(usize),
    release: unsafe extern "stdcall" fn(usize) -> i32,
    one: unsafe extern "stdcall" fn(usize) -> i32,
    some: unsafe extern "stdcall" fn(usize) -> i32,
}
#[repr(C)]
struct Task {
    base: Base,
    execute: unsafe extern "stdcall" fn(usize),
}
#[repr(C)]
struct Visitor {
    base: Base,
    visit: unsafe extern "stdcall" fn(*mut Visitor, *const Text),
    browser: u32,
}
#[repr(C)]
struct Text {
    data: *const u16,
    len: usize,
    destructor: usize,
}
type Lookup = unsafe extern "C" fn(i32) -> usize;
type Post = unsafe extern "C" fn(i32, *mut Task) -> i32;
struct Api {
    lookup: Lookup,
    post: Post,
    bridge: String,
}
// Set by the CEF UI thread. File IO stays on the polling thread.
static OBSERVED: AtomicU32 = AtomicU32::new(0);
const UI_TASK: u32 = 1;
const BROWSER: u32 = 2;
const DOCUMENT: u32 = 4;
const BAD_BROWSER: u32 = 8;
const BAD_FRAME: u32 = 16;
const DEFERRED: u32 = 32;
static API: OnceLock<Api> = OnceLock::new();
static KNOWN: LazyLock<Mutex<Vec<u32>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static NEXT: AtomicU32 = AtomicU32::new(1);
static QUEUED: AtomicBool = AtomicBool::new(false);
unsafe extern "stdcall" fn add(_: usize) {}
unsafe extern "stdcall" fn release(_: usize) -> i32 {
    0
}
unsafe extern "stdcall" fn one(_: usize) -> i32 {
    0
}
unsafe extern "stdcall" fn some(_: usize) -> i32 {
    1
}
fn base(size: usize) -> Base {
    Base {
        size,
        add,
        release,
        one,
        some,
    }
}
unsafe fn method(object: usize, offset: usize) -> Option<usize> {
    unsafe {
        // CEF appends methods to these C tables. Validate just the prefix
        // used by this operation. An unreadable or shorter object is inert.
        if object == 0 || object % 4 != 0 || !readable(object, offset + 4) {
            return None;
        }
        let bytes = ptr::read(object as *const usize);
        if bytes % 4 != 0 || bytes < mem::size_of::<Base>().max(offset + 4) {
            return None;
        }
        let function = ptr::read((object + offset) as *const usize);
        executable(function).then_some(function)
    }
}
unsafe fn unref(object: usize) {
    unsafe {
        if let Some(function) = method(object, 8) {
            let f: unsafe extern "stdcall" fn(usize) -> i32 = mem::transmute(function);
            f(object);
        }
    }
}
unsafe fn matches_browser(browser: usize, id: u32) -> bool {
    unsafe {
        // get_identifier is the first read of a browser-specific value.
        // Confirm the lookup result before asking for either frame.
        let Some(get) = method(browser, 60) else {
            return false;
        };
        if method(browser, 8).is_none() || method(browser, 76).is_none() {
            return false;
        }
        let identify: unsafe extern "stdcall" fn(usize) -> i32 = mem::transmute(get);
        identify(browser) == id as i32
    }
}
unsafe fn frame(browser: usize) -> usize {
    unsafe {
        let Some(function) = method(browser, 76) else {
            return 0;
        };
        let f: unsafe extern "stdcall" fn(usize) -> usize = mem::transmute(function);
        f(browser)
    }
}
unsafe fn execute(frame: usize, script: &str) {
    unsafe {
        let Some(function) = method(frame, 76) else {
            return;
        };
        let wide: Vec<_> = script.encode_utf16().collect();
        let value = Text {
            data: wide.as_ptr(),
            len: wide.len(),
            destructor: 0,
        };
        let empty = Text {
            data: ptr::null(),
            len: 0,
            destructor: 0,
        };
        let f: unsafe extern "stdcall" fn(usize, *const Text, *const Text, i32) =
            mem::transmute(function);
        f(frame, &value, &empty, 1);
    }
}
unsafe extern "stdcall" fn received(visitor: *mut Visitor, text: *const Text) {
    unsafe {
        if readable(text as usize, mem::size_of::<Text>()) {
            let len = (*text).len;
            let data = (*text).data;
            if len > 0 && len <= 32768 && readable(data as usize, len * 2) {
                if let Ok(payload) = String::from_utf16(std::slice::from_raw_parts(data, len)) {
                    let key = (*visitor).browser | 0x80000000;
                    let accepted = super::receive_browser(key, &payload);
                    if accepted {
                        OBSERVED.fetch_or(DOCUMENT, Ordering::Relaxed);
                    }
                    if accepted {
                        if let Some(api) = API.get() {
                            let browser = (api.lookup)((*visitor).browser as i32);
                            if browser != 0 {
                                let main = if matches_browser(browser, (*visitor).browser) {
                                    frame(browser)
                                } else {
                                    0
                                };
                                if main != 0 {
                                    let acknowledged = serde_json::to_string(&payload).unwrap();
                                    execute(
                                        main,
                                        &format!(
                                            "window[Symbol.for('samp.translator.dom.v1')]?.acknowledge({acknowledged});"
                                        ),
                                    );
                                    unref(main);
                                }
                                unref(browser);
                            }
                        }
                    }
                }
            }
        }
        // Release ownership only after the callback's last browser access.
        (*visitor.cast::<OwnedVisitor>()).reads.complete();
    }
}
#[repr(C)]
struct OwnedVisitor {
    interface: Visitor,
    reads: ReadState,
}

// CEF may discard a read when the frame disappears. Retry after ten
// mailbox polls, but never lend an outstanding callback to another browser.
#[derive(Default)]
struct ReadState {
    age: AtomicU32,
    outstanding: AtomicU32,
}
impl ReadState {
    fn begin(&self) -> bool {
        let age = self.age.fetch_add(1, Ordering::AcqRel);
        if (1..10).contains(&age) {
            return false;
        }
        if age >= 10 {
            self.age.store(1, Ordering::Release);
        }
        self.outstanding.fetch_add(1, Ordering::AcqRel);
        true
    }

    fn complete(&self) {
        self.age.store(0, Ordering::Release);
        self.outstanding.fetch_sub(1, Ordering::AcqRel);
    }

    fn idle(&self) -> bool {
        self.outstanding.load(Ordering::Acquire) == 0
    }
}
static VISITORS: LazyLock<Mutex<Vec<(u32, usize)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
unsafe fn visitor(browser: u32) -> Option<*mut OwnedVisitor> {
    let mut visitors = VISITORS.lock().ok()?;
    if let Some((_, address)) = visitors.iter().find(|(id, _)| *id == browser) {
        return Some(*address as *mut OwnedVisitor);
    }
    if visitors.len() >= 32 {
        let known = KNOWN.lock().ok()?;
        for (previous, address) in visitors.iter_mut() {
            let pointer = *address as *mut OwnedVisitor;
            if !known.contains(previous) && unsafe { (*pointer).reads.idle() } {
                *previous = browser;
                unsafe {
                    (*pointer).interface.browser = browser;
                }
                return Some(pointer);
            }
        }
        return None;
    }
    // CEF may retain callbacks across navigation. Keep this bounded pool alive
    // for the process lifetime, matching the pinned translator module.
    let pointer = Box::into_raw(Box::new(OwnedVisitor {
        interface: Visitor {
            base: base(24),
            visit: received,
            browser,
        },
        reads: ReadState::default(),
    }));
    visitors.push((browser, pointer as usize));
    Some(pointer)
}
unsafe extern "stdcall" fn poll(_: usize) {
    unsafe {
        let Some(api) = API.get() else {
            QUEUED.store(false, Ordering::Release);
            return;
        };
        OBSERVED.fetch_or(UI_TASK, Ordering::Relaxed);
        let mut ids = KNOWN.lock().unwrap().clone();
        // Revisit early IDs while the full scan progresses. The first
        // sweep can pass them before the launcher creates its UI.
        static ROUND: AtomicU32 = AtomicU32::new(0);
        let round = ROUND.fetch_add(1, Ordering::Relaxed);
        let start = 1 + (round % 8) * 4;
        for id in start..start + 4 {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for _ in 0..32 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            if id > 8192 {
                NEXT.store(1, Ordering::Relaxed);
                break;
            }
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        for id in ids {
            let browser = (api.lookup)(id as i32);
            if browser == 0 {
                let mut known = KNOWN.lock().unwrap();
                if let Some(index) = known.iter().position(|v| *v == id) {
                    known.swap_remove(index);
                    drop(known);
                    super::closed(id | 0x80000000);
                }
                continue;
            }
            if !matches_browser(browser, id) {
                OBSERVED.fetch_or(BAD_BROWSER, Ordering::Relaxed);
                unref(browser);
                continue;
            }
            {
                let mut known = KNOWN.lock().unwrap();
                if !known.contains(&id) && known.len() < 32 {
                    known.push(id);
                }
            }
            let main = frame(browser);
            if main == 0 {
                unref(browser);
                continue;
            }
            if method(main, 76).is_none()
                || method(main, 8).is_none()
                || method(browser, 88).is_none()
            {
                OBSERVED.fetch_or(BAD_FRAME, Ordering::Relaxed);
                unref(main);
                unref(browser);
                continue;
            }
            OBSERVED.fetch_or(BROWSER, Ordering::Relaxed);
            if let Some(command) = super::script_for(id | 0x80000000, false, &api.bridge) {
                execute(main, &command.js);
                // The bootstrap may remove the very frame that a same-poll
                // lookup would still return. Resolve it on the next UI task.
                if command.bootstrap {
                    unref(main);
                    unref(browser);
                    continue;
                }
            }
            if let Some(function) = method(browser, 88) {
                let wide: Vec<_> = api.bridge.encode_utf16().collect();
                let name = Text {
                    data: wide.as_ptr(),
                    len: wide.len(),
                    destructor: 0,
                };
                let find: unsafe extern "stdcall" fn(usize, *const Text) -> usize =
                    mem::transmute(function);
                let mailbox = find(browser, &name);
                if mailbox != 0 {
                    if let Some(function) = method(mailbox, 64)
                        && method(mailbox, 8).is_some()
                    {
                        if let Some(visitor) = visitor(id) {
                            if (*visitor).reads.begin() {
                                let get: unsafe extern "stdcall" fn(usize, *mut Visitor) =
                                    mem::transmute(function);
                                get(mailbox, visitor.cast());
                            }
                        }
                    }
                    unref(mailbox);
                }
            }
            unref(main);
            unref(browser);
        }
        QUEUED.store(false, Ordering::Release);
    }
}
#[derive(Debug, PartialEq)]
struct Interfaces {
    owner: usize,
    lookup: usize,
    post: usize,
}

fn select(
    loaded: &[usize],
    mut get: impl FnMut(usize, &[u8]) -> usize,
) -> Result<Interfaces, &'static str> {
    let mut found = None;
    for &owner in loaded {
        let lookup = get(owner, b"cef_browser_host_get_browser_by_identifier\0");
        if lookup == 0 {
            continue;
        }
        let post = get(owner, b"cef_post_task\0");
        if post == 0 {
            continue;
        }
        if found
            .replace(Interfaces {
                owner,
                lookup,
                post,
            })
            .is_some()
        {
            return Err("multiple browser hosts");
        }
    }
    found.ok_or("browser lookup and UI task interface not found")
}

pub(super) unsafe fn install(loaded: &[usize]) -> Result<(), &'static str> {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW,
    };
    unsafe {
        let api = select(loaded, |module, name| GetProcAddress(module, name.as_ptr()))?;
        let mut held = ptr::null_mut();
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            api.owner as _,
            &mut held,
        ) == 0
        {
            return Err("browser host unloaded");
        }
        if held as usize != api.owner
            || GetProcAddress(
                api.owner,
                c"cef_browser_host_get_browser_by_identifier"
                    .as_ptr()
                    .cast(),
            ) != api.lookup
            || GetProcAddress(api.owner, c"cef_post_task".as_ptr().cast()) != api.post
            || !executable(api.lookup)
            || !executable(api.post)
        {
            FreeLibrary(held);
            return Err("invalid browser exports");
        }
        // Only a successful post and a running task establish readiness.
        // Never query or select an API version on the host's behalf.
        if API
            .set(Api {
                lookup: mem::transmute(api.lookup),
                post: mem::transmute(api.post),
                bridge: format!("samp-translator-{}", GetCurrentProcessId()),
            })
            .is_err()
        {
            FreeLibrary(held);
            return Err("browser host already active");
        }
        // Keep the host resident as long as our process-lifetime tasks.
        Ok(())
    }
}

pub(super) unsafe fn run(log: &std::path::Path) {
    use std::io::Write;
    let mut recorded = 0;
    unsafe {
        let Some(api) = API.get() else { return };
        let task = Box::into_raw(Box::new(Task {
            base: base(mem::size_of::<Task>()),
            execute: poll,
        }));
        let mut interval = 100;
        loop {
            std::thread::sleep(Duration::from_millis(interval));
            let seen = OBSERVED.load(Ordering::Relaxed);
            if seen != recorded {
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(log)
                {
                    for (bit, label) in [
                        (UI_TASK, "UI task accepted"),
                        (BROWSER, "browser and main frame verified"),
                        (DOCUMENT, "document bridge active"),
                        (BAD_BROWSER, "browser identity or method table mismatch"),
                        (BAD_FRAME, "missing frame or script interface"),
                        (DEFERRED, "UI task deferred, retrying"),
                    ] {
                        if seen & !recorded & bit != 0 {
                            let _ = writeln!(file, "CEF: {label}");
                        }
                    }
                }
                recorded = seen;
            }
            if !QUEUED.swap(true, Ordering::AcqRel) {
                if (api.post)(0, task) == 0 {
                    OBSERVED.fetch_or(DEFERRED, Ordering::Relaxed);
                    QUEUED.store(false, Ordering::Release);
                    interval = (interval * 2).min(2000);
                } else {
                    interval = 100;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_discovery_needs_one_provider_and_no_version_or_hash() {
        let exports = |owner, name: &[u8]| match (owner, name) {
            (1 | 3 | 4, b"cef_browser_host_get_browser_by_identifier\0") => 10,
            (2 | 3 | 4, b"cef_post_task\0") => 11,
            _ => 0,
        };
        assert!(select(&[1, 2], exports).is_err());
        assert_eq!(select(&[2, 3], exports).unwrap().owner, 3);
        assert!(select(&[3, 4], exports).is_err());
    }

    #[test]
    fn browser_tables_may_grow_and_must_identify_the_requested_browser() {
        unsafe extern "stdcall" fn identity(_: usize) -> i32 {
            7
        }
        let mut table = [identity as *const () as usize; 36];
        let browser = table.as_mut_ptr() as usize;
        unsafe {
            table[0] = 144;
            assert!(matches_browser(browser, 7));
            assert!(!matches_browser(browser, 8));
            table[0] = 76;
            assert!(!matches_browser(browser, 7));
            table[0] = 104;
            table[76 / 4] = browser;
            std::hint::black_box(&table);
            assert!(!matches_browser(browser, 7));
            assert!(method(0, 76).is_none());
        }
    }

    #[test]
    fn discarded_mailbox_read_recovers_without_reassigning_late_callback() {
        let reads = ReadState::default();
        assert!(reads.begin());
        for _ in 0..9 {
            assert!(!reads.begin());
        }
        assert!(reads.begin());
        reads.complete();
        assert!(!reads.idle());
        assert!(reads.begin());
        reads.complete();
        reads.complete();
        assert!(reads.idle());
        assert!(reads.begin());
        reads.complete();
    }
}
