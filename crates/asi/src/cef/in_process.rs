use super::transport::readable;
use std::{
    ffi::CStr,
    mem, ptr,
    sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn K32EnumProcessModules(
        process: isize,
        modules: *mut usize,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn GetCurrentProcess() -> isize;
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
    fn GetCurrentProcessId() -> u32;
    fn CreateThread(
        a: usize,
        b: usize,
        f: unsafe extern "system" fn(usize) -> u32,
        d: usize,
        e: u32,
        id: usize,
    ) -> usize;
    fn CloseHandle(h: usize) -> i32;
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
        if !readable(object, offset + 4) {
            return None;
        }
        let function = ptr::read((object + offset) as *const usize);
        readable(function, 1).then_some(function)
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
                        if let Some(api) = API.get() {
                            let browser = (api.lookup)((*visitor).browser as i32);
                            if browser != 0 {
                                let main = frame(browser);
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
            if !readable(browser, 104) || ptr::read(browser as *const usize) != 104 {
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
            if !readable(main, 124) || ptr::read(main as *const usize) != 124 {
                unref(main);
                unref(browser);
                continue;
            }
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
                    if let Some(function) = method(mailbox, 64) {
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
unsafe extern "system" fn worker(_: usize) -> u32 {
    unsafe {
        let task = Box::into_raw(Box::new(Task {
            base: base(mem::size_of::<Task>()),
            execute: poll,
        }));
        loop {
            std::thread::sleep(Duration::from_millis(100));
            if API.get().is_none() {
                std::thread::sleep(Duration::from_millis(900));
                let mut modules = [0usize; 512];
                let mut bytes = 0;
                if K32EnumProcessModules(
                    GetCurrentProcess(),
                    modules.as_mut_ptr(),
                    mem::size_of_val(&modules) as u32,
                    &mut bytes,
                ) == 0
                {
                    continue;
                }
                for module in modules.into_iter().take((bytes as usize / 4).min(512)) {
                    let lookup = GetProcAddress(
                        module,
                        b"cef_browser_host_get_browser_by_identifier\0".as_ptr(),
                    );
                    let post = GetProcAddress(module, b"cef_post_task\0".as_ptr());
                    let version = GetProcAddress(module, b"cef_api_version\0".as_ptr());
                    let hash = GetProcAddress(module, b"cef_api_hash\0".as_ptr());
                    if [lookup, post, version, hash].contains(&0) {
                        continue;
                    }
                    let version = mem::transmute::<usize, unsafe extern "C" fn() -> i32>(version)();
                    if version <= 0 {
                        continue;
                    }
                    let hash = mem::transmute::<usize, unsafe extern "C" fn(i32, i32) -> *const i8>(
                        hash,
                    )(version, 0);
                    if hash.is_null() {
                        continue;
                    }
                    // These are CEF interface hashes for the actual callback layout used here.
                    // Unknown layouts leave the independent external transport available.
                    if !matches!(
                        CStr::from_ptr(hash).to_bytes(),
                        b"a77810510fbf0ff5ee9768cf572941a9311c316c"
                            | b"31f010dcb8bbd8be436e337ba8e440216940ee17"
                            | b"c63591fb321ac707f8710f296a8ae1ec05a575db"
                    ) {
                        continue;
                    }
                    API.set(Api {
                        lookup: mem::transmute(lookup),
                        post: mem::transmute(post),
                        bridge: format!("samp-translator-{}", GetCurrentProcessId()),
                    })
                    .ok();

                    break;
                }
            }
            if let Some(api) = API.get() {
                if !QUEUED.swap(true, Ordering::AcqRel) {
                    if (api.post)(0, task) == 0 {
                        QUEUED.store(false, Ordering::Release);
                    }
                }
            }
        }
    }
}
pub(super) unsafe fn start() {
    unsafe {
        let thread = CreateThread(0, 0, worker, 0, 0, 0);
        if thread != 0 {
            CloseHandle(thread);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
