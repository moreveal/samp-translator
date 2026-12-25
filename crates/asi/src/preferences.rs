use crate::view::{MODES, PAGES};
use std::{
    fs,
    net::SocketAddr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

pub fn dir(root: &Path) -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| root.to_owned())
        .join("SAMPTranslator/v1")
}
pub fn save(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, text)?;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe {
        MoveFileExW(
            wide(&tmp).as_ptr(),
            wide(path).as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        let e = std::io::Error::last_os_error();
        let _ = fs::remove_file(tmp);
        return Err(e);
    }
    Ok(())
}
fn endpoint(dir: &Path, a: SocketAddr) -> PathBuf {
    dir.join("servers")
        .join(format!(
            "{}_{}",
            a.ip().to_canonical().to_string().replace(':', "_"),
            a.port()
        ))
        .join("settings")
}
fn route(src: &str, dst: &str) -> Option<usize> {
    MODES
        .iter()
        .position(|m| m.0.split_once('-') == Some((src, dst)))
}
pub fn store(dir: &Path, addr: Option<SocketAddr>, page: usize, mode: usize, flags: u32) {
    if let Some((src, dst)) = MODES[mode].0.split_once('-') {
        let _ = save(&dir.join("player"), &format!("{dst} {flags}"));
        if let Some(a) = addr {
            let _ = save(&endpoint(dir, a), &format!("{src} {page}"));
        }
    }
}
pub fn load(
    dir: &Path,
    addr: Option<SocketAddr>,
    legacy: (usize, usize, u32),
) -> (usize, usize, u32) {
    let Ok(player) = fs::read_to_string(dir.join("player")) else {
        if addr.is_some() {
            store(dir, addr, legacy.0, legacy.1, legacy.2);
        }
        return legacy;
    };
    let Some((dst, bits)) = player.split_once(' ') else {
        return legacy;
    };
    let flags = bits.parse::<u32>().unwrap_or(legacy.2) & 1023;
    let server = addr
        .and_then(|a| fs::read_to_string(endpoint(dir, a)).ok())
        .unwrap_or_default();
    let (src, codec) = server.split_once(' ').unwrap_or(("", "0"));
    let page = codec
        .parse::<usize>()
        .ok()
        .filter(|n| *n < PAGES.len())
        .unwrap_or(0);
    let mode = route(src, dst)
        .or_else(|| route(if dst == "en" { "ru" } else { "en" }, dst))
        .unwrap_or(0);
    (
        page,
        mode,
        if src.is_empty() || src == dst {
            flags | 16
        } else {
            flags
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_profiles() {
        let dir = std::env::temp_dir().join(format!(
            "st-pref-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let a = Some("127.0.0.1:7777".parse().unwrap());
        let b = Some("127.0.0.1:7778".parse().unwrap());
        let start = (2, route("ko", "ru").unwrap(), 47);
        assert_eq!(load(&dir, a, start), start);
        assert_eq!(load(&dir, b, start).2 & 16, 16);
        store(&dir, b, 1, route("ru", "en").unwrap(), 33);
        assert_eq!(load(&dir, a, start), (2, route("ko", "en").unwrap(), 33));
        assert_eq!(load(&dir, b, start), (1, route("ru", "en").unwrap(), 33));
        assert!(
            !endpoint(&dir, "[::1]:7777".parse().unwrap())
                .file_name()
                .unwrap()
                .to_string_lossy()
                .contains(':')
        );
        assert_eq!(load(&dir.join("player"), a, start), start);
        let _ = fs::remove_dir_all(dir);
    }
}
