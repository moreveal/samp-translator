use super::discovery::{Candidate, Image};
use super::return_bridge;
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
use std::{
    ffi::c_void,
    fs::OpenOptions,
    io::Write,
    mem, ptr,
    sync::{Mutex, OnceLock},
    time::Duration,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
    fn GetCurrentThreadId() -> u32;
    fn CreateThread(
        a: usize,
        b: usize,
        f: unsafe extern "system" fn(usize) -> u32,
        d: usize,
        e: u32,
        id: usize,
    ) -> usize;
    fn CloseHandle(h: usize) -> i32;
    fn VirtualQuery(address: *const c_void, info: *mut Region, length: usize) -> usize;
    fn K32EnumProcessModules(
        process: isize,
        modules: *mut usize,
        size: u32,
        needed: *mut u32,
    ) -> i32;
    fn GetCurrentProcess() -> isize;
}
#[repr(C)]
struct Region {
    base: usize,
    allocation: usize,
    protection: u32,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}
pub(super) fn log(message: &str) {
    if cfg!(test) {
        return;
    }
    static LINES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if LINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= 1024 {
        return;
    }

    // TODO(SAMP-38): Remove temporary CEF diagnostics after live validation.
    if let Some(root) = crate::preferences::dir() {
        let _ = std::fs::create_dir_all(&root);
        if let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("cef-diagnostic.log"))
        {
            let process = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() };
            let _ = writeln!(file, "[{process}] {message}");
        }
    }
}
pub(super) unsafe fn readable(address: usize, size: usize) -> bool {
    unsafe {
        let Some(end) = address.checked_add(size) else {
            return false;
        };
        let mut cursor = address;
        while cursor < end {
            let mut region: Region = mem::zeroed();
            if VirtualQuery(cursor as _, &mut region, mem::size_of::<Region>()) == 0
                || region.state != 0x1000
                || region.protect & 0x100 != 0
                || !matches!(
                    region.protect & 0xff,
                    0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80
                )
            {
                return false;
            }
            let Some(next) = region.base.checked_add(region.size) else {
                return false;
            };
            if next <= cursor {
                return false;
            }
            cursor = next.min(end);
        }
        true
    }
}
unsafe fn module_image(base: usize) -> Option<(Vec<u8>, Vec<(usize, usize)>, Vec<(usize, usize)>)> {
    unsafe {
        if !readable(base, 4096) {
            return None;
        }
        let pe = *(base.wrapping_add(0x3c) as *const u32) as usize;
        if pe > 2048 || *(base as *const u16) != 0x5a4d || *((base + pe) as *const u32) != 0x4550 {
            return None;
        }
        let opt = base + pe + 24;
        let size = *((opt + 56) as *const u32) as usize;
        if size > 128 * 1024 * 1024 {
            return None;
        }
        let mut executable = Vec::new();
        let mut writable = Vec::new();
        let mut data = vec![0u8; size];
        let mut offset = 0;
        while offset < size {
            let mut region: Region = mem::zeroed();
            if VirtualQuery((base + offset) as _, &mut region, mem::size_of::<Region>()) == 0 {
                return None;
            }
            let end = (region.base + region.size).min(base + size) - base;
            if end <= offset {
                return None;
            }
            if region.state == 0x1000 && region.protect & 0x101 == 0 {
                data[offset..end].copy_from_slice(std::slice::from_raw_parts(
                    (base + offset) as *const u8,
                    end - offset,
                ));
                let protection = region.protect & 0xff;
                if matches!(protection, 0x10 | 0x20 | 0x40 | 0x80) {
                    executable.push((offset, end));
                }
                if matches!(protection, 0x04 | 0x08 | 0x40 | 0x80) {
                    writable.push((offset, end));
                }
            }
            offset = end;
        }
        Some((data, executable, writable))
    }
}
struct State {
    candidate: Candidate,
    resolve: usize,
    registry: usize,
    stride: usize,
}
static STATE: OnceLock<State> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
static ACTIVE: std::sync::LazyLock<Mutex<std::collections::BTreeSet<u32>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::BTreeSet::new()));
static BROWSER_NAMES: Mutex<Vec<(Vec<u8>, u32)>> = Mutex::new(Vec::new());
unsafe extern "C" fn observe(name: usize, _text: usize) {
    unsafe {
        let mut copied = Vec::new();
        for offset in 0..256 {
            if !readable(name + offset, 1) {
                return;
            }
            let byte = ptr::read((name + offset) as *const u8);
            copied.push(byte);
            if byte == 0 {
                if copied.len() > 1 {
                    let mut names = BROWSER_NAMES.lock().unwrap();
                    if let Some((_, thread)) = names.iter_mut().find(|(name, _)| *name == copied) {
                        *thread = GetCurrentThreadId();
                    } else if names.len() < 32 {
                        names.push((copied, GetCurrentThreadId()));
                    }
                }
                return;
            }
        }
    }
}
unsafe fn identity(module: usize) -> Option<(usize, usize, usize)> {
    unsafe {
        let getter = GetProcAddress(module, b"getBrowserShowState\0".as_ptr());
        if getter == 0 || !readable(getter, 160) {
            return None;
        }
        let bytes = std::slice::from_raw_parts(getter as *const u8, 160);
        let decoder = Decoder::with_ip(32, bytes, getter as u64, DecoderOptions::NONE);
        let mut resolver = None;
        let mut stride = None;
        let mut registry = None;
        for ins in decoder {
            if ins.mnemonic() == Mnemonic::Ret {
                break;
            }
            if resolver.is_none()
                && ins.mnemonic() == Mnemonic::Call
                && ins.op0_kind() == OpKind::NearBranch32
            {
                resolver = Some(ins.near_branch32() as usize);
            }
            if ins.mnemonic() == Mnemonic::Imul
                && ins.op0_register() == Register::ECX
                && ins.op2_kind() == OpKind::Immediate32
            {
                stride = Some(ins.immediate32() as usize);
            }
            if stride.is_some()
                && ins.mnemonic() == Mnemonic::Add
                && ins.op0_register() == Register::ECX
                && ins.op1_kind() == OpKind::Immediate32
            {
                registry = Some(ins.immediate32() as usize);
            }
        }
        let stride = stride?;
        let registry = registry?;
        let resolver = resolver?;
        (stride >= 4 && stride <= 65536 && readable(registry, 4) && readable(resolver, 1))
            .then_some((resolver, registry, stride))
    }
}
#[repr(C)]
struct Text {
    data: *const u16,
    length: u32,
}
unsafe extern "C" fn tick() {
    unsafe {
        let Ok(_lock) = LOCK.try_lock() else { return };
        let Some(state) = STATE.get() else { return };
        let names = BROWSER_NAMES.lock().unwrap().clone();
        let resolve: unsafe extern "C" fn(*const u8) -> i32 = mem::transmute(state.resolve);
        let mut current = std::collections::BTreeSet::new();
        let mut removed = Vec::new();
        for (name, thread) in names {
            if thread != GetCurrentThreadId() {
                continue;
            }
            let index = resolve(name.as_ptr());
            if index < 0 {
                removed.push(name);
                continue;
            }
            let Some(record) = (index as usize)
                .checked_mul(state.stride)
                .and_then(|v| state.registry.checked_add(v))
            else {
                continue;
            };
            if !readable(record, 4) {
                continue;
            }
            let browser = ptr::read(record as *const u32);
            current.insert(browser);
            let c = &state.candidate;
            if !readable(c.initialized as usize, 1)
                || ptr::read_volatile(c.initialized as *const u8) == 0
                || !readable(c.context_slot as usize, 4)
            {
                continue;
            }
            let context = ptr::read_volatile(c.context_slot as *const usize);
            if !readable(context, 4800) {
                continue;
            }
            let Some(script) = super::script(browser) else {
                continue;
            };
            let utf16: Vec<_> = script.encode_utf16().collect();
            let value = Text {
                data: utf16.as_ptr(),
                length: utf16.len() as u32,
            };
            let send: unsafe extern "thiscall" fn(*const usize, u32, *const Text) =
                mem::transmute(c.sender as usize);
            send(c.context_slot as *const usize, browser, &value);
        }
        if let Ok(mut names) = BROWSER_NAMES.lock() {
            names.retain(|(name, _)| !removed.contains(name));
        }
        if let Ok(mut active) = ACTIVE.lock() {
            for browser in active.difference(&current) {
                super::closed(*browser);
            }
            *active = current;
        }
    }
}
unsafe extern "system" fn worker(_: usize) -> u32 {
    unsafe {
        log("CEF external-host discovery starting.");
        let mut modules = [0usize; 512];
        let mut bytes = 0;
        for _ in 0..90 {
            std::thread::sleep(Duration::from_secs(1));
            if K32EnumProcessModules(
                GetCurrentProcess(),
                modules.as_mut_ptr(),
                mem::size_of_val(&modules) as u32,
                &mut bytes,
            ) == 0
            {
                continue;
            }
            let mut event_module = 0;
            let mut candidates = Vec::new();
            let mut identities = Vec::new();
            let mut returns = Vec::new();
            for &module in modules.iter().take((bytes as usize / 4).min(modules.len())) {
                if GetProcAddress(module, b"onMainloop_c\0".as_ptr()) != 0
                    && GetProcAddress(module, b"onInjectCode_c\0".as_ptr()) != 0
                {
                    event_module = module
                }
                if let Some((data, executable, writable)) = module_image(module) {
                    if !data.windows(10).any(|s| s == b"ExecuteJs\0") {
                        continue;
                    }
                    let image = Image {
                        base: module as u32,
                        data: &data,
                        executable,
                        writable,
                    };
                    let discovered = image.discover();
                    if !discovered.is_empty() {
                        if let Some(address) = image.return_dispatch() {
                            returns.push(address);
                        }
                        if let Some(value) = identity(module) {
                            identities.push(value);
                        }
                    }
                    candidates.extend(discovered);
                }
            }
            log(&format!(
                "Discovery pass: event interface {}, sender candidates {}.",
                event_module != 0,
                candidates.len()
            ));
            if event_module == 0 || candidates.is_empty() {
                continue;
            }
            if candidates.len() != 1 || identities.len() != 1 {
                log("Ambiguous transport discovery.");
                return 1;
            }
            let candidate = candidates.remove(0);
            log(&format!(
                "Unique sender found. Context slot {:#x}. Registration worker thread {}.",
                candidate.context_slot,
                GetCurrentThreadId()
            ));
            if returns.len() != 1 || !return_bridge::install(returns[0] as usize) {
                log("No verified local return dispatcher. CEF translation unavailable.");
                return 1;
            }
            let (resolve, registry, stride) = identities.remove(0);
            STATE
                .set(State {
                    candidate,
                    resolve,
                    registry,
                    stride,
                })
                .ok();
            let connect: unsafe extern "C" fn(unsafe extern "C" fn(usize, usize)) -> u32 =
                mem::transmute(GetProcAddress(event_module, b"onInjectCode_c\0".as_ptr()));
            let mainloop: unsafe extern "C" fn(unsafe extern "C" fn()) -> u32 =
                mem::transmute(GetProcAddress(event_module, b"onMainloop_c\0".as_ptr()));
            let token = connect(observe);
            let loop_token = mainloop(tick);
            log(&format!(
                "Subscribed. Event token {token}, loop token {loop_token}. CEF DOM observation enabled by translator settings."
            ));
            return 0;
        }
        log("No compatible live transport discovered.");
        1
    }
}
pub(super) unsafe fn start() {
    unsafe {
        let h = CreateThread(0, 0, worker, 0, 0, 0);
        if h != 0 {
            CloseHandle(h);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(address: usize, size: usize, allocation: u32, protection: u32) -> usize;
        fn VirtualProtect(address: usize, size: usize, protection: u32, old: *mut u32) -> i32;
        fn VirtualFree(address: usize, size: usize, operation: u32) -> i32;
    }
    #[test]
    fn context_across_different_page_protections() {
        unsafe {
            let allocation = VirtualAlloc(0, 8192, 0x3000, 0x04);
            assert_ne!(allocation, 0);
            let mut old = 0;
            assert_ne!(VirtualProtect(allocation + 4096, 4096, 0x40, &mut old), 0);
            assert!(readable(allocation + 128, 4800));
            assert_ne!(VirtualProtect(allocation + 4096, 4096, 0x01, &mut old), 0);
            assert!(!readable(allocation + 128, 4800));
            assert_ne!(VirtualProtect(allocation + 4096, 4096, 0x104, &mut old), 0);
            assert!(!readable(allocation + 128, 4800));
            assert!(!readable(usize::MAX - 4, 8));
            assert_ne!(VirtualFree(allocation, 0, 0x8000), 0);
        }
    }
}
