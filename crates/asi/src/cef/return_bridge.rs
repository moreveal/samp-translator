use super::transport::{log, readable};
use std::{
    ffi::c_void,
    mem, ptr,
    sync::OnceLock,
    sync::atomic::{AtomicU32, Ordering},
};
static ORIGINAL: OnceLock<usize> = OnceLock::new();
pub static RECEIVED: AtomicU32 = AtomicU32::new(0);
const METHOD: &str = "SAMPTranslatorBridgeV1";

unsafe fn native_text(value: usize, limit: usize) -> Option<String> {
    unsafe {
        if !readable(value, 8) {
            return None;
        }
        let data = ptr::read(value as *const usize);
        let len = ptr::read((value + 4) as *const u32) as usize;
        if len == 0 || len > limit {
            return None;
        }
        // Method names are UTF-8. Payload variants can hold UTF-16.
        if readable(data, len) {
            if let Ok(text) =
                std::str::from_utf8(std::slice::from_raw_parts(data as *const u8, len))
            {
                if !text.contains(char::from(0)) {
                    return Some(text.to_owned());
                }
            }
        }
        if readable(data, len * 2) {
            return String::from_utf16(std::slice::from_raw_parts(data as *const u16, len)).ok();
        }
        None
    }
}
unsafe extern "C" fn dispatch(owner: usize, namespace: usize, method: usize, args: usize) -> i32 {
    unsafe {
        if native_text(namespace, 32).as_deref() == Some("cef")
            && native_text(method, 64).as_deref() == Some(METHOD)
        {
            // TODO(SAMP-38): Remove temporary callback-boundary diagnostics.
            log("CEF local method callback received.");
            if readable(args, 8) {
                let start = ptr::read(args as *const usize);
                let end = ptr::read((args + 4) as *const usize);
                if end.checked_sub(start) == Some(32)
                    && readable(start, 32)
                    && ptr::read((start + 24) as *const u8) == 5
                {
                    if let Some(payload) = native_text(start, 32768) {
                        if super::receive(owner, &payload) {
                            RECEIVED.fetch_add(1, Ordering::AcqRel);
                        } else {
                            log("CEF local message rejected by document validation.");
                        }
                    } else {
                        log("CEF local payload could not be decoded.");
                    }
                    return 0;
                }
            }
            log("CEF DOM bridge received an incompatible payload.");
            return 0;
        }
        let Some(address) = ORIGINAL.get() else {
            return 0;
        };
        let original: unsafe extern "C" fn(usize, usize, usize, usize) -> i32 =
            mem::transmute(*address);
        original(owner, namespace, method, args)
    }
}
pub unsafe fn install(address: usize) -> bool {
    unsafe {
        let Ok(original) =
            minhook::MinHook::create_hook(address as *mut c_void, dispatch as *mut c_void)
        else {
            log("Local return dispatcher hook creation failed.");
            return false;
        };
        if ORIGINAL.set(original as usize).is_err() {
            return false;
        }
        if minhook::MinHook::enable_hook(address as *mut c_void).is_err() {
            log("Local return dispatcher hook activation failed.");
            return false;
        }
        log("Local CEF return dispatcher installed.");
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[repr(C)]
    struct NativeString {
        data: usize,
        len: usize,
        storage: [usize; 4],
    }
    #[repr(C)]
    struct Variant {
        value: NativeString,
        tag: u8,
        padding: [u8; 7],
    }
    unsafe extern "C" fn original(_: usize, _: usize, _: usize, _: usize) -> i32 {
        1717
    }
    #[test]
    fn namespace_and_method_match_the_host_packet() {
        let method = METHOD.as_bytes();
        let other = b"unrelated";
        let namespace = b"cef";
        let method = NativeString {
            data: method.as_ptr() as usize,
            len: method.len(),
            storage: [0; 4],
        };
        let other = NativeString {
            data: other.as_ptr() as usize,
            len: other.len(),
            storage: [0; 4],
        };
        let namespace = NativeString {
            data: namespace.as_ptr() as usize,
            len: namespace.len(),
            storage: [0; 4],
        };
        let payload = b"{}";
        let value = Variant {
            value: NativeString {
                data: payload.as_ptr() as usize,
                len: payload.len(),
                storage: [0; 4],
            },
            tag: 5,
            padding: [0; 7],
        };
        assert_eq!(mem::size_of::<Variant>(), 32);
        let start = &value as *const Variant as usize;
        let arguments = [start, start + 32, start + 32];
        ORIGINAL.set(original as *const () as usize).unwrap();
        unsafe {
            assert_eq!(
                dispatch(
                    0,
                    &namespace as *const _ as usize,
                    &method as *const _ as usize,
                    arguments.as_ptr() as usize
                ),
                0
            );
            assert_eq!(
                dispatch(
                    0,
                    &other as *const _ as usize,
                    &method as *const _ as usize,
                    arguments.as_ptr() as usize
                ),
                1717
            );
        }
    }
}
