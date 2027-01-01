use super::discovery::{Candidate, Image};
use super::return_bridge;
use iced_x86::{Decoder, DecoderOptions, Mnemonic, OpKind, Register};
use std::{
    ffi::c_void,
    mem, ptr,
    sync::{Mutex, OnceLock},
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetProcAddress(module: usize, name: *const u8) -> usize;
    fn GetCurrentThreadId() -> u32;
    fn VirtualQuery(address: *const c_void, info: *mut Region, length: usize) -> usize;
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
pub(super) unsafe fn executable(address: usize) -> bool {
    let mut region: Region = unsafe { mem::zeroed() };
    address != 0
        && unsafe { VirtualQuery(address as *const _, &mut region, mem::size_of::<Region>()) } != 0
        && region.state == 0x1000
        && region.protect & 0x100 == 0
        && matches!(region.protect & 0xff, 0x10 | 0x20 | 0x40 | 0x80)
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
// Both callback exports must share an owner. The browser resolver can live
// in a separate module. Only its owner needs an image for sender discovery.
#[derive(Debug, PartialEq)]
struct Interfaces {
    mainloop: usize,
    connect: usize,
    browser: usize,
    getter: usize,
}
fn interfaces(
    modules: &[usize],
    lookup: impl Fn(usize, &'static [u8]) -> usize,
) -> Option<Interfaces> {
    let mut events = None;
    let mut resolver = None;
    for &module in modules {
        let mainloop = lookup(module, b"onMainloop_c\0");
        if mainloop != 0 {
            let connect = lookup(module, b"onInjectCode_c\0");
            if connect != 0 && events.replace((mainloop, connect)).is_some() {
                return None;
            }
        }
        let getter = lookup(module, b"getBrowserShowState\0");
        if getter != 0 && resolver.replace((module, getter)).is_some() {
            return None;
        }
    }
    let (mainloop, connect) = events?;
    let (browser, getter) = resolver?;
    Some(Interfaces {
        mainloop,
        connect,
        browser,
        getter,
    })
}

fn image_buffer(size: usize) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(size).ok()?;
    data.resize(size, 0);
    Some(data)
}

unsafe fn module_image(base: usize) -> Option<(Vec<u8>, Vec<(usize, usize)>, Vec<(usize, usize)>)> {
    unsafe {
        let header = crate::client::copy::<4096>(base)?;
        let pe = u32::from_le_bytes(header[60..64].try_into().ok()?) as usize;
        if pe > 2048 || &header[..2] != b"MZ" || &header[pe..pe + 4] != b"PE\0\0" {
            return None;
        }
        let opt = pe + 24;
        let size = u32::from_le_bytes(header[opt + 56..opt + 60].try_into().ok()?) as usize;
        if !(4096..=128 * 1024 * 1024).contains(&size) {
            return None;
        }
        let limit = base.checked_add(size)?;
        let mut executable = Vec::new();
        let mut writable = Vec::new();
        let mut data = image_buffer(size)?;
        let mut offset = 0;
        while offset < size {
            let mut region: Region = mem::zeroed();
            if VirtualQuery((base + offset) as _, &mut region, mem::size_of::<Region>()) == 0 {
                return None;
            }
            let end = region
                .base
                .checked_add(region.size)?
                .min(limit)
                .checked_sub(base)?;
            if end <= offset || region.allocation != base {
                return None;
            }
            if region.state == 0x1000 && region.protect & 0x101 == 0 {
                if !crate::client::read_into(base + offset, &mut data[offset..end]) {
                    return None;
                }
                let protection = region.protect & 0xff;
                if matches!(protection, 0x10 | 0x20 | 0x40 | 0x80) {
                    executable.try_reserve(1).ok()?;
                    executable.push((offset, end));
                }
                if matches!(protection, 0x04 | 0x08 | 0x40 | 0x80) {
                    writable.try_reserve(1).ok()?;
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
unsafe fn identity(getter: usize) -> Option<(usize, usize, usize)> {
    unsafe {
        let bytes = crate::client::copy::<160>(getter)?;
        let decoder = Decoder::with_ip(32, &bytes, getter as u64, DecoderOptions::NONE);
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
pub(super) unsafe fn install(loaded: &[usize]) -> Result<(), &'static str> {
    unsafe {
        let api = interfaces(loaded, |module, name| GetProcAddress(module, name.as_ptr()))
            .ok_or("missing or ambiguous browser interfaces")?;
        let (resolve, registry, stride) = identity(api.getter).ok_or("resolver unavailable")?;
        let (data, executable, writable) =
            module_image(api.browser).ok_or("snapshot unavailable")?;
        let image = Image {
            base: api.browser as u32,
            data: &data,
            executable,
            writable,
        };
        let Ok([candidate]) = <[_; 1]>::try_from(image.discover()) else {
            return Err("missing or ambiguous sender");
        };
        let Some(dispatch) = image.return_dispatch() else {
            return Err("missing or ambiguous dispatcher");
        };
        drop(data);
        if !return_bridge::install(dispatch as usize) {
            return Err("dispatcher unavailable");
        }
        STATE
            .set(State {
                candidate,
                resolve,
                registry,
                stride,
            })
            .ok();
        let connect: unsafe extern "C" fn(unsafe extern "C" fn(usize, usize)) -> u32 =
            mem::transmute(api.connect);
        let mainloop: unsafe extern "C" fn(unsafe extern "C" fn()) -> u32 =
            mem::transmute(api.mainloop);
        connect(observe);
        mainloop(tick);

        Ok(())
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
    fn only_the_external_browser_owner_can_request_an_image() {
        let lookup = |module: usize, name: &[u8]| match (module, name) {
            (1 | 3 | 4, b"onMainloop_c\0") => 10,
            (1 | 3 | 5, b"onInjectCode_c\0") => 11,
            (2 | 3, b"getBrowserShowState\0") => 12,
            _ => 0,
        };
        let unrelated = [9; 512];
        assert_eq!(interfaces(&unrelated, lookup), None);
        for missing_or_ambiguous in [&[1, 9][..], &[2, 9], &[4, 5, 2], &[1, 3], &[2, 3]] {
            assert_eq!(interfaces(missing_or_ambiguous, lookup), None);
        }
        for (loaded, browser) in [(&[9, 2, 1][..], 2), (&[3, 9], 3)] {
            assert_eq!(
                interfaces(loaded, lookup),
                Some(Interfaces {
                    mainloop: 10,
                    connect: 11,
                    browser,
                    getter: 12,
                })
            );
        }
    }

    #[test]
    fn image_allocation_failure_is_recoverable() {
        use std::{os::windows::process::CommandExt, process::Command};
        const CHILD: &str = "SAMP_TEST_CEF_ADDRESS_SPACE";
        if std::env::var_os(CHILD).is_none() {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "cef::transport::tests::image_allocation_failure_is_recoverable",
                ])
                .env(CHILD, "1")
                .creation_flags(0x08000000)
                .output()
                .unwrap();
            assert!(output.status.success(), "{output:?}");
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
            return;
        }
        // Reserve address ranges without committing RAM, only in this x86
        // child. Reproduce the failed allocation from the release dump.
        let mut ranges = [0; 64];
        unsafe {
            for range in &mut ranges {
                *range = VirtualAlloc(0, 64 * 1024 * 1024, 0x2000, 0x01);
                if *range == 0 {
                    break;
                }
            }
            let failed = image_buffer(89_407_488).is_none();
            for address in ranges.into_iter().take_while(|&v| v != 0) {
                assert_ne!(VirtualFree(address, 0, 0x8000), 0);
            }
            assert!(failed);
        }
        assert_eq!(image_buffer(4096).unwrap(), [0; 4096]);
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
