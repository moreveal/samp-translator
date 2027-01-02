use crate::view::MODES;
use samp_text::Page;
use std::{
    fs,
    net::SocketAddr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

pub fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("SAMPTranslator/v1"))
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
pub(crate) fn endpoint(dir: &Path, a: SocketAddr) -> PathBuf {
    dir.join("servers")
        .join(format!(
            "{}_{}",
            a.ip().to_canonical().to_string().replace(':', "_"),
            a.port()
        ))
        .join("settings")
}
// These bits travel with the settings frame, never with global player flags.
pub const LEARNING: u32 = 8192;
pub const AUTO: u32 = 16384;
pub const SAME: u32 = 32768;
pub const SOURCE: u32 = LEARNING | AUTO | SAME;

pub fn resolve(mode: usize, flags: u32, code: &str) -> Option<(usize, u32)> {
    let dst = MODES[mode].0.split_once('-')?.1;
    let flags = flags & !SOURCE;
    if code == dst {
        // There is no identity translation worker. Keep the target unchanged.
        Some((mode, flags | AUTO | SAME))
    } else {
        Some((route(code, dst)?, flags | AUTO))
    }
}

fn route(src: &str, dst: &str) -> Option<usize> {
    MODES
        .iter()
        .position(|m| m.0.split_once('-') == Some((src, dst)))
}
pub fn detected(dir: Option<&Path>, addr: Option<SocketAddr>) -> Option<Page> {
    let path = endpoint(dir?, addr?).with_file_name("encoding");
    Page::from_id(
        fs::read_to_string(path)
            .ok()?
            .trim()
            .strip_prefix("stable ")?
            .parse()
            .ok()?,
    )
}

pub fn remember(dir: &Path, addr: SocketAddr, page: Option<Page>) -> std::io::Result<()> {
    let path = endpoint(dir, addr).with_file_name("encoding");
    if let Some(page) = page {
        save(&path, &format!("stable {}", page.windows_id()))
    } else {
        match fs::remove_file(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

pub fn remember_source(dir: &Path, addr: SocketAddr, code: &str) -> std::io::Result<()> {
    save(&endpoint(dir, addr), &format!("auto {code} verified"))
}

pub fn stored_flags(flags: u32, provisional: bool) -> u32 {
    if provisional && flags & AUTO != 0 {
        (flags & !SOURCE) | LEARNING
    } else {
        flags
    }
}

pub fn store(dir: &Path, addr: Option<SocketAddr>, mode: usize, flags: u32) {
    if let Some((src, dst)) = MODES[mode].0.split_once('-') {
        // A failed player write must not combine the new server language
        // with the previous target and outgoing flags on restart.
        if save(&dir.join("player"), &format!("{dst} {}", flags & !SOURCE)).is_err() {
            return;
        }
        if let Some(a) = addr {
            let value = match flags & SOURCE {
                LEARNING if flags & 16 != 0 => "auto paused".to_owned(),
                LEARNING => "auto pending".to_owned(),
                AUTO => format!("auto {src} verified"),
                SAME => dst.to_owned(),
                state if state == AUTO | SAME => format!("auto {dst} verified"),
                _ => src.to_owned(),
            };
            let _ = save(&endpoint(dir, a), &value);
        }
    }
}
pub fn load(dir: Option<&Path>, addr: Option<SocketAddr>, legacy: (usize, u32)) -> (usize, u32) {
    // Legacy files cannot prove which endpoint supplied their source language.
    // Migrate only the player fields, even if a connection is already active.
    let fallback = MODES
        .get(legacy.0)
        .and_then(|m| m.0.split_once('-'))
        .map(|(_, dst)| dst);
    let legacy_flags = if fallback.is_none() {
        (legacy.1 & !768) | 16
    } else {
        legacy.1
    };
    let player = dir.and_then(|path| fs::read_to_string(path.join("player")).ok());
    let saved = player
        .as_deref()
        .and_then(|s| s.split_once(' '))
        .and_then(|(dst, bits)| {
            let flags = bits.parse::<u32>().ok()?;
            (flags <= 8191
                && MODES
                    .iter()
                    .any(|m| m.0.split_once('-').is_some_and(|(_, d)| d == dst)))
            .then_some((dst, flags))
        });
    let (dst, flags) = match saved {
        Some(settings) => settings,
        None => {
            // Match the native menu's initial player language.
            let dst = fallback.unwrap_or("ru");
            // A missing player file alongside existing profiles is data loss,
            // not a first launch. Re-importing the installation's flags would
            // silently restore outgoing translation on the next connection.
            if let Some(path) = dir
                && matches!(path.join("player").try_exists(), Ok(false))
                && matches!(path.join("servers").try_exists(), Ok(false))
            {
                let _ = save(&path.join("player"), &format!("{dst} {}", legacy_flags));
                (dst, legacy_flags)
            } else {
                (dst, legacy_flags & !(256 | 512))
            }
        }
    };
    let file = dir.zip(addr).map(|(path, a)| endpoint(path, a));
    let server = file.as_ref().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
    let new_server = server.is_empty() && file.is_some_and(|p| matches!(p.try_exists(), Ok(false)));
    // A legacy page index (including malformed or obsolete values) carries no evidence.
    let mut fields = server.split_whitespace();
    let first = fields.next().unwrap_or_default();
    let automatic = first == "auto" || first.is_empty();
    let src = if automatic {
        fields.next().unwrap_or_default()
    } else {
        first
    };
    let configured = route(src, dst);
    let mode = configured
        .or_else(|| route(if dst == "en" { "ru" } else { "en" }, dst))
        .unwrap_or(0);
    let flags = if saved.is_none() { flags | 16 } else { flags };
    if automatic {
        // Older guesses could be based entirely on client startup messages.
        if fields.next() == Some("verified") && let Some(result) = resolve(mode, flags, src) {
            return result;
        }
        // Waiting for evidence is a temporary gate in Features::select.
        // Do not turn it into a persistent pause on a new connection.
        let flags = if saved.is_some() && server.trim() == "auto" {
            // Previous builds saved the temporary wait as a pause. Explicit
            // pauses now have a separate marker while detection is pending.
            flags & !16
        } else if new_server || first == "auto" {
            flags
        } else {
            flags | 16
        };
        return (mode, flags | LEARNING);
    }
    if src == dst {
        return (mode, flags | SAME);
    }
    if configured.is_none() {
        (mode, flags | 16 | LEARNING)
    } else {
        (mode, flags)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_after_cache_removal_and_failed_replace() {
        let root = std::env::temp_dir().join(format!(
            "st-restart-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let alice = root.join("alice/v1");
        let bob = root.join("bob/v1");
        let a = Some("127.0.0.1:7777".parse().unwrap());
        let b = Some("127.0.0.1:7778".parse().unwrap());
        let first = route("ru", "en").unwrap();
        let swapped = route("en", "ru").unwrap();
        let legacy = (first, 47);
        let chinese_menu = 33 | (3 << 6) | 4096;
        store(&alice, a, route("ko", "en").unwrap(), 33);
        store(&alice, b, first, 33);
        store(&alice, b, swapped, chinese_menu);
        store(&bob, a, first, 47);
        let cache = root.join("cache");
        save(&cache.join("observation"), "sample").unwrap();
        fs::remove_dir_all(cache).unwrap();
        assert_eq!(
            load(Some(&alice), a, legacy),
            (route("ko", "ru").unwrap(), chinese_menu)
        );
        assert_eq!(load(Some(&alice), b, legacy), (swapped, chinese_menu));
        assert_eq!(load(Some(&bob), a, legacy), (first, 47));
        // Deny replacement, as another Windows process may do while reading.
        use std::os::windows::fs::OpenOptionsExt;
        let player = alice.join("player");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&player)
            .unwrap();
        assert!(save(&player, "en 768").is_err());
        store(&alice, b, first, 768);
        assert!(
            !player
                .with_extension(format!("{}.tmp", std::process::id()))
                .exists()
        );
        drop(held);
        assert_eq!(load(Some(&alice), b, legacy), (swapped, chinese_menu));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn automatic_source_is_local_and_can_be_pinned() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("auto-{}", std::process::id()));
        let server = Some("127.0.0.1:7777".parse().unwrap());
        let other = Some("127.0.0.1:7778".parse().unwrap());
        let initial = (route("en", "ru").unwrap(), 47);
        assert_eq!(load(Some(&dir), server, initial).1 & SOURCE, LEARNING);
        save(&endpoint(&dir, server.unwrap()), "auto en").unwrap();
        assert_eq!(load(Some(&dir), server, initial).1 & SOURCE, LEARNING);
        store(&dir, server, initial.0, 47 | LEARNING | 16);
        assert_ne!(load(Some(&dir), server, initial).1 & 16, 0);
        save(&endpoint(&dir, server.unwrap()), "auto").unwrap();
        let (mode, flags) = load(Some(&dir), server, initial);
        assert_eq!(flags & (16 | SOURCE), LEARNING);
        let (mode, flags) = resolve(mode, flags, "fr").unwrap();
        assert!(crate::compat::Features::session(1, false).select(mode, flags).active);
        store(&dir, server, mode, stored_flags(flags, true));
        assert_eq!(load(Some(&dir), server, initial).1 & SOURCE, LEARNING);
        assert_eq!(stored_flags(flags & !SOURCE, true), flags & !SOURCE);
        for code in ["es", "ru", "pt"] {
            let (mode, flags) = resolve(initial.0, 47, code).unwrap();
            let player = fs::read(dir.join("player")).unwrap();
            remember_source(&dir, server.unwrap(), code).unwrap();
            assert_eq!(fs::read(dir.join("player")).unwrap(), player);
            assert_eq!(load(Some(&dir), server, initial).1, flags);
            store(&dir, server, mode, flags);
            assert_eq!(load(Some(&dir), server, initial).1, flags);
            assert_eq!(load(Some(&dir), other, initial).1 & SOURCE, LEARNING);
        }
        store(&dir, server, initial.0, 47 | SAME);
        assert_eq!(load(Some(&dir), server, initial).1, 47 | SAME);
        let mode = route("pt", "ru").unwrap();
        store(&dir, server, mode, 47);
        assert_eq!(load(Some(&dir), server, initial), (mode, 47));
        store(&dir, server, mode, 47 | LEARNING);
        assert_eq!(load(Some(&dir), server, initial).1 & SOURCE, LEARNING);
        fs::remove_dir_all(dir).unwrap();
    }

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
        let address = "127.0.0.1:7777".parse().unwrap();
        let example = "45.66.166.172:7777".parse().unwrap();
        assert_eq!(
            endpoint(&dir, example),
            dir.join("servers/45.66.166.172_7777/settings")
        );
        let a = Some(address);
        let b = Some("127.0.0.1:7778".parse().unwrap());
        let start = (route("ko", "ru").unwrap(), 47);
        assert_eq!(load(Some(&dir), a, start).1 & 16, 16);
        assert!(!endpoint(&dir, address).exists());
        assert_eq!(fs::read_to_string(dir.join("player")).unwrap(), "ru 47");
        store(&dir, a, start.0, start.1 | 1024 | 2048);
        assert_eq!(load(Some(&dir), a, start).1, start.1 | 1024 | 2048);
        store(&dir, a, start.0, start.1);
        assert_eq!(load(Some(&dir), a, start), start);
        assert_eq!(load(Some(&dir), b, start).1 & (16 | LEARNING), LEARNING);
        store(&dir, b, route("ru", "en").unwrap(), 33);
        assert_eq!(load(Some(&dir), a, start), (route("ko", "en").unwrap(), 33));
        assert_eq!(load(Some(&dir), b, start), (route("ru", "en").unwrap(), 33));
        let ipv6 = "[2001:db8::1]:7777".parse().unwrap();
        assert_eq!(
            endpoint(&dir, ipv6),
            dir.join("servers/2001_db8__1_7777/settings")
        );
        store(&dir, Some(ipv6), route("uk", "en").unwrap(), 33);
        assert_eq!(
            load(
                Some(&dir),
                Some("[2001:0db8:0:0:0:0:0:1]:7777".parse().unwrap()),
                start
            ),
            (route("uk", "en").unwrap(), 33)
        );
        assert_eq!(load(Some(&dir.join("player")), a, start).1 & 16, 16);
        assert_eq!(load(None, a, start).1 & 16, 16);
        assert_eq!(load(Some(&dir), None, start).1 & 16, 16);
        for legacy in ["ko 3", "ko 999", "ko", "ko -1"] {
            save(&endpoint(&dir, address), legacy).unwrap();
            assert_eq!(load(Some(&dir), a, start), (route("ko", "en").unwrap(), 33));
            assert_eq!(detected(Some(&dir), a), None);
        }
        save(&endpoint(&dir, address).with_file_name("encoding"), "950").unwrap();
        assert_eq!(detected(Some(&dir), a), None);
        remember(&dir, address, Some(Page::Cp950)).unwrap();
        assert_eq!(detected(Some(&dir), a), Some(Page::Cp950));
        assert_eq!(detected(Some(&dir), b), None);
        store(&dir, a, route("ko", "en").unwrap(), 33);
        assert_eq!(detected(Some(&dir), a), Some(Page::Cp950));
        remember(&dir, address, None).unwrap();
        assert_eq!(detected(Some(&dir), a), None);
        save(
            &endpoint(&dir, address).with_file_name("encoding"),
            "stable 3",
        )
        .unwrap();
        assert_eq!(detected(Some(&dir), a), None);
        for damaged in ["bad 0", ""] {
            save(&endpoint(&dir, address), damaged).unwrap();
            assert_eq!(load(Some(&dir), a, start).1 & 16, 16);
            assert_eq!(load(Some(&dir), b, start), (route("ru", "en").unwrap(), 33));
        }
        let v6 = Some("[::ffff:127.0.0.1]:7778".parse().unwrap());
        assert_eq!(load(Some(&dir), v6, start), load(Some(&dir), b, start));
        fs::remove_file(dir.join("player")).unwrap();
        let old_installation = (route("ru", "en").unwrap(), 768);
        for _ in 0..2 {
            let (_, flags) = load(Some(&dir), b, old_installation);
            assert_eq!(flags & (16 | 768), 16);
            assert!(!dir.join("player").exists());
        }
        for broken in ["en 99999", "missing", "bogus 768", "ru -1"] {
            save(&dir.join("player"), broken).unwrap();
            assert_eq!(load(Some(&dir), b, old_installation).1 & (16 | 768), 16);
        }
        store(&dir, b, route("ru", "en").unwrap(), 33);
        assert_eq!(
            load(Some(&dir), b, old_installation),
            (old_installation.0, 33)
        );
        let _ = fs::remove_dir_all(dir);
    }
}
