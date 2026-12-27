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
pub fn model(dir: Option<&Path>, root: &Path) -> String {
    let path = dir.map(|dir| dir.join("model"));
    if let Some(path) = &path {
        match fs::read_to_string(path) {
            Ok(value) => return value,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return String::new(),
        }
    }
    let old = fs::read_to_string(root.join("model.txt")).unwrap_or_default();
    let choice = match old.trim() {
        "install" | "madlad" => "madlad",
        _ => "fast",
    };
    // Installation consent only applies to the installation that requested it.
    // Record a default too, so another game cannot override this first launch.
    if let Some(path) = path {
        let _ = save(&path, choice);
    }
    choice.to_owned()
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
        // A failed player write must not combine the new server language
        // with the previous target and outgoing flags on restart.
        if save(&dir.join("player"), &format!("{dst} {flags}")).is_err() {
            return;
        }
        if let Some(a) = addr {
            let _ = save(&endpoint(dir, a), &format!("{src} {page}"));
        }
    }
}
pub fn load(
    dir: Option<&Path>,
    addr: Option<SocketAddr>,
    legacy: (usize, usize, u32),
) -> (usize, usize, u32) {
    // Legacy files cannot prove which endpoint supplied their source language.
    // Migrate only the player fields, even if a connection is already active.
    let fallback = MODES
        .get(legacy.1)
        .and_then(|m| m.0.split_once('-'))
        .map(|(_, dst)| dst);
    let player = dir.and_then(|path| fs::read_to_string(path.join("player")).ok());
    let saved = player
        .as_deref()
        .and_then(|s| s.split_once(' '))
        .and_then(|(dst, bits)| {
            let flags = bits.parse::<u32>().ok()?;
            (flags <= 4095
                && MODES
                    .iter()
                    .any(|m| m.0.split_once('-').is_some_and(|(_, d)| d == dst)))
            .then_some((dst, flags))
        });
    let (dst, flags) = match saved {
        Some(settings) => settings,
        None => {
            let Some(dst) = fallback else {
                return (0, 0, legacy.2 | 16);
            };
            // A missing player file alongside existing profiles is data loss,
            // not a first launch. Re-importing the installation's flags would
            // silently restore outgoing translation on the next connection.
            if let Some(path) = dir
                && matches!(path.join("player").try_exists(), Ok(false))
                && matches!(path.join("servers").try_exists(), Ok(false))
            {
                let _ = save(&path.join("player"), &format!("{dst} {}", legacy.2));
                (dst, legacy.2)
            } else {
                (dst, legacy.2 & !(256 | 512))
            }
        }
    };
    let server = dir
        .zip(addr)
        .and_then(|(path, a)| fs::read_to_string(endpoint(path, a)).ok())
        .unwrap_or_default();
    let (src, codec) = server.split_once(' ').unwrap_or(("", ""));
    let page = codec.parse::<usize>().ok().filter(|n| *n < PAGES.len());
    let configured = route(src, dst);
    let mode = configured
        .or_else(|| route(if dst == "en" { "ru" } else { "en" }, dst))
        .unwrap_or(0);
    (
        page.unwrap_or(0),
        mode,
        if saved.is_none() || configured.is_none() || page.is_none() {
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
        let game = root.join("game/SAMPTranslator");
        let other = root.join("second/SAMPTranslator");
        save(&game.join("model.txt"), "install").unwrap();
        assert_eq!(model(Some(&alice), &game), "madlad");
        assert_eq!(model(Some(&alice), &other), "madlad");
        assert_eq!(model(Some(&bob), &other), "fast");
        assert_eq!(model(Some(&bob), &game), "fast");
        assert_eq!(fs::read_to_string(game.join("model.txt")).unwrap(), "install");
        assert!(!other.exists());
        let a = Some("127.0.0.1:7777".parse().unwrap());
        let b = Some("127.0.0.1:7778".parse().unwrap());
        let first = route("ru", "en").unwrap();
        let swapped = route("en", "ru").unwrap();
        let legacy = (1, first, 47);
        let chinese_menu = 33 | (3 << 6);
        store(&alice, a, 2, route("ko", "en").unwrap(), 33);
        store(&alice, b, 3, first, 33);
        store(&alice, b, 3, swapped, chinese_menu);
        store(&bob, a, 0, first, 47);
        let cache = root.join("cache");
        save(&cache.join("observation"), "sample").unwrap();
        fs::remove_dir_all(cache).unwrap();
        assert_eq!(
            load(Some(&alice), a, legacy),
            (2, route("ko", "ru").unwrap(), chinese_menu)
        );
        assert_eq!(load(Some(&alice), b, legacy), (3, swapped, chinese_menu));
        assert_eq!(load(Some(&bob), a, legacy), (0, first, 47));
        // Deny replacement, as another Windows process may do while reading.
        use std::os::windows::fs::OpenOptionsExt;
        let player = alice.join("player");
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&player)
            .unwrap();
        assert!(save(&player, "en 768").is_err());
        store(&alice, b, 0, first, 768);
        assert!(
            !player
                .with_extension(format!("{}.tmp", std::process::id()))
                .exists()
        );
        drop(held);
        assert_eq!(load(Some(&alice), b, legacy), (3, swapped, chinese_menu));
        fs::remove_dir_all(root).unwrap();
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
        let start = (2, route("ko", "ru").unwrap(), 47);
        assert_eq!(load(Some(&dir), a, start).2 & 16, 16);
        assert!(!endpoint(&dir, address).exists());
        assert_eq!(fs::read_to_string(dir.join("player")).unwrap(), "ru 47");
        store(&dir, a, start.0, start.1, start.2 | 1024 | 2048);
        assert_eq!(load(Some(&dir), a, start).2, start.2 | 1024 | 2048);
        store(&dir, a, start.0, start.1, start.2);
        assert_eq!(load(Some(&dir), a, start), start);
        assert_eq!(load(Some(&dir), b, start).2 & 16, 16);
        store(&dir, b, 1, route("ru", "en").unwrap(), 33);
        assert_eq!(
            load(Some(&dir), a, start),
            (2, route("ko", "en").unwrap(), 33)
        );
        assert_eq!(
            load(Some(&dir), b, start),
            (1, route("ru", "en").unwrap(), 33)
        );
        let ipv6 = "[2001:db8::1]:7777".parse().unwrap();
        assert_eq!(
            endpoint(&dir, ipv6),
            dir.join("servers/2001_db8__1_7777/settings")
        );
        store(&dir, Some(ipv6), 3, route("uk", "en").unwrap(), 33);
        assert_eq!(
            load(
                Some(&dir),
                Some("[2001:0db8:0:0:0:0:0:1]:7777".parse().unwrap()),
                start
            ),
            (3, route("uk", "en").unwrap(), 33)
        );
        assert_eq!(load(Some(&dir.join("player")), a, start).2 & 16, 16);
        assert_eq!(load(None, a, start).2 & 16, 16);
        assert_eq!(load(Some(&dir), None, start).2 & 16, 16);
        for damaged in ["ko 999", "bad 0", "ko", "ko -1"] {
            save(&endpoint(&dir, address), damaged).unwrap();
            assert_eq!(load(Some(&dir), a, start).2 & 16, 16);
            assert_eq!(
                load(Some(&dir), b, start),
                (1, route("ru", "en").unwrap(), 33)
            );
        }
        let v6 = Some("[::ffff:127.0.0.1]:7778".parse().unwrap());
        assert_eq!(load(Some(&dir), v6, start), load(Some(&dir), b, start));
        fs::remove_file(dir.join("player")).unwrap();
        let old_installation = (0, route("ru", "en").unwrap(), 768);
        for _ in 0..2 {
            let (_, _, flags) = load(Some(&dir), b, old_installation);
            assert_eq!(flags & (16 | 768), 16);
            assert!(!dir.join("player").exists());
        }
        for broken in ["en 99999", "missing", "bogus 768", "ru -1"] {
            save(&dir.join("player"), broken).unwrap();
            assert_eq!(load(Some(&dir), b, old_installation).2 & (16 | 768), 16);
        }
        store(&dir, b, 1, route("ru", "en").unwrap(), 33);
        assert_eq!(
            load(Some(&dir), b, old_installation),
            (1, old_installation.1, 33)
        );
        let _ = fs::remove_dir_all(dir);
    }
}
