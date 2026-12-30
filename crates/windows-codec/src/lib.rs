//! Safe boundary for the Windows single- and double-byte pages used by samp-text.
#![cfg(windows)]
use windows_sys::Win32::Globalization::{
    MB_ERR_INVALID_CHARS, MultiByteToWideChar, WC_NO_BEST_FIT_CHARS, WideCharToMultiByte,
};

pub fn decode(id: u32, bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return Some(String::new());
    }
    let len = i32::try_from(bytes.len()).ok()?;
    let mut wide = vec![0u16; bytes.len()];
    // Explicit lengths exclude the terminator. Both slices live through the call.
    let n = unsafe {
        MultiByteToWideChar(
            id,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            len,
            wide.as_mut_ptr(),
            len,
        )
    };
    (n > 0)
        .then(|| String::from_utf16(&wide[..n as usize]).ok())
        .flatten()
}

pub fn encode(id: u32, text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let wide: Vec<_> = text.encode_utf16().collect();
    let capacity = i32::try_from(wide.len().checked_mul(2)?).ok()?;
    let mut bytes = vec![0u8; capacity as usize];
    let mut substituted = 0;
    // The destination is bounded in bytes and the input in UTF-16 code units.
    let n = unsafe {
        WideCharToMultiByte(
            id,
            WC_NO_BEST_FIT_CHARS,
            wide.as_ptr(),
            wide.len() as i32,
            bytes.as_mut_ptr(),
            capacity,
            std::ptr::null(),
            &mut substituted,
        )
    };
    if n == 0 || substituted != 0 {
        return None;
    }
    bytes.truncate(n as usize);
    Some(bytes)
}
