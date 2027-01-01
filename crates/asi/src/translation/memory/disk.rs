//! Independently encrypted partitions for each server. Only the cache worker accesses these files.
use crate::online::protect_cache;
use miniz_oxide::{deflate::compress_to_vec_zlib, inflate::decompress_to_vec_zlib_with_limit};
use std::{
    fs::{self, Metadata, OpenOptions},
    io::{self, ErrorKind, Read, Write},
    net::IpAddr,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    time::SystemTime,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, MOVEFILE_REPLACE_EXISTING,
    MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

pub(super) const PARTS: u8 = 16;
const FILE_LIMIT: usize = 3 << 20;
const PLAIN_LIMIT: usize = 4 << 20;
const TOTAL_LIMIT: u64 = 256 << 20;

fn invalid() -> io::Error {
    io::Error::from(ErrorKind::InvalidData)
}

// Match the canonical endpoint names used by preferences::endpoint, including IPv6.
fn server_name(dir: &Path) -> Option<&str> {
    let server = dir.parent()?;
    if dir.file_name()? != "cache" || server.parent()?.file_name()? != "servers" {
        return None;
    }
    let name = server.file_name()?.to_str()?;
    let (host, port) = name.rsplit_once('_')?;
    let ip = host
        .replace('_', ":")
        .parse::<IpAddr>()
        .ok()?
        .to_canonical();
    let port = port.parse::<u16>().ok()?;
    (format!("{}_{port}", ip.to_string().replace(':', "_")) == name).then_some(name)
}

fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => Err(invalid()),
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn directory(path: &Path, create: bool) -> io::Result<bool> {
    // Check parents before opening a child. Do not follow junctions.
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if part.as_os_str().is_empty() {
            continue;
        }
        if create && metadata(part)?.is_none() {
            match fs::create_dir(part) {
                Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        match metadata(part)? {
            None => return Ok(false),
            Some(m) if !m.is_dir() => return Err(invalid()),
            _ => {}
        }
    }
    Ok(true)
}

fn filename(part: u8) -> String {
    format!("translations-{part:02x}.bin")
}

// Keep the opt-out outside the partition set so clearing data never opts a server in.
pub(super) fn enabled(dir: &Path) -> io::Result<bool> {
    marker_absent(dir, "cache.disabled")
}
pub(super) fn set_enabled(dir: &Path, enabled: bool) -> io::Result<()> {
    set_marker(dir, "cache.disabled", !enabled)
}
pub(super) fn assisted(dir: &Path) -> io::Result<bool> {
    Ok(!marker_absent(dir, "cache.assisted")?)
}
pub(super) fn set_assisted(dir: &Path, on: bool) -> io::Result<()> {
    set_marker(dir, "cache.assisted", on)
}
fn marker_absent(dir: &Path, name: &str) -> io::Result<bool> {
    server_name(dir).ok_or_else(invalid)?;
    let server = dir.parent().ok_or_else(invalid)?;
    if !directory(server, false)? {
        return Ok(true);
    }
    match metadata(&server.join(name))? {
        None => Ok(true),
        Some(m) if m.is_file() => Ok(false),
        _ => Err(invalid()),
    }
}

fn set_marker(dir: &Path, name: &str, present: bool) -> io::Result<()> {
    if marker_absent(dir, name)? != present {
        return Ok(());
    }
    let server = dir.parent().ok_or_else(invalid)?;
    let marker = server.join(name);
    if !present {
        fs::remove_file(marker)
    } else {
        if !directory(server, true)? {
            return Err(invalid());
        }
        fs::File::create_new(marker)?.sync_all()
    }
}

fn binding(dir: &Path, part: u8) -> io::Result<Vec<u8>> {
    if part >= PARTS {
        return Err(invalid());
    }
    let name = server_name(dir).ok_or_else(invalid)?;
    Ok(format!("SAMPTranslator/cache/1/{name}/{part}\0").into_bytes())
}

pub(super) fn load(dir: &Path, part: u8) -> io::Result<Vec<u8>> {
    let prefix = binding(dir, part)?;
    if !directory(dir, false)? {
        return Ok(Vec::new());
    }
    let path = dir.join(filename(part));
    let Some(m) = metadata(&path)? else {
        return Ok(Vec::new());
    };
    if !m.is_file() || m.len() > FILE_LIMIT as u64 {
        return Err(invalid());
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut sealed = Vec::with_capacity(m.len() as usize);
    file.take(FILE_LIMIT as u64 + 1).read_to_end(&mut sealed)?;
    if sealed.len() > FILE_LIMIT {
        return Err(invalid());
    }
    let payload = protect_cache(&sealed, false).ok_or_else(invalid)?;
    let compressed = payload
        .strip_prefix(prefix.as_slice())
        .ok_or_else(invalid)?;
    decompress_to_vec_zlib_with_limit(compressed, PLAIN_LIMIT).map_err(|_| invalid())
}

pub(super) fn save(dir: &Path, part: u8, plain: &[u8]) -> io::Result<()> {
    if plain.len() > PLAIN_LIMIT {
        return Err(invalid());
    }
    let mut payload = binding(dir, part)?;
    payload.extend(compress_to_vec_zlib(plain, 1));
    if payload.len() > FILE_LIMIT {
        return Err(invalid());
    }
    let sealed = protect_cache(&payload, true).ok_or_else(invalid)?;
    if sealed.len() > FILE_LIMIT || !directory(dir, true)? {
        return Err(invalid());
    }
    let path = dir.join(filename(part));
    if metadata(&path)?.is_some_and(|m| !m.is_file()) {
        return Err(invalid());
    }
    // Exclusive creation avoids overwriting a pre-existing temp file or link.
    let tmp = dir.join(format!("{}.{}.tmp", filename(part), std::process::id()));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let result = file.write_all(&sealed).and_then(|_| file.sync_all());
    drop(file);
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let result = result.and_then(|_| {
        if unsafe {
            MoveFileExW(
                wide(&tmp).as_ptr(),
                wide(&path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

struct Snapshot {
    dir: PathBuf,
    part: u8,
    bytes: u64,
    modified: SystemTime,
}

fn snapshots(dir: &Path, all: bool) -> io::Result<Vec<Snapshot>> {
    server_name(dir).ok_or_else(invalid)?;
    let servers = dir.parent().and_then(Path::parent).ok_or_else(invalid)?;
    let mut result = Vec::new();
    if !directory(servers, false)? {
        return Ok(result);
    }
    for entry in fs::read_dir(servers)? {
        let server = entry?.path();
        let candidate = server.join("cache");
        if (!all && candidate != dir) || server_name(&candidate).is_none() {
            continue;
        }
        let ordinary = |path: &Path| matches!(metadata(path), Ok(Some(m)) if m.is_dir());
        if !ordinary(&server) || !ordinary(&candidate) {
            continue;
        }
        for part in 0..PARTS {
            if let Ok(Some(m)) = metadata(&candidate.join(filename(part)))
                && m.is_file()
            {
                result.push(Snapshot {
                    dir: candidate.clone(),
                    part,
                    bytes: m.len(),
                    modified: m.modified()?,
                });
            }
        }
    }
    Ok(result)
}

fn remove(dir: &Path, part: u8) -> io::Result<()> {
    server_name(dir).ok_or_else(invalid)?;
    if directory(dir, false)? {
        let path = dir.join(filename(part));
        if metadata(&path)?.is_some_and(|m| m.is_file()) {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

pub(super) fn clear(dir: &Path, all: bool) -> io::Result<()> {
    for snapshot in snapshots(dir, all)? {
        remove(&snapshot.dir, snapshot.part)?;
    }
    Ok(())
}

pub(super) fn usage(dir: &Path) -> io::Result<(u32, u32)> {
    let (mut current, mut total) = (0u32, 0u32);
    for file in snapshots(dir, true)? {
        let bytes = u32::try_from(file.bytes).unwrap_or(u32::MAX);
        if file.dir == dir {
            current = current.saturating_add(bytes);
        }
        total = total.saturating_add(bytes);
    }
    Ok((current, total))
}

pub(super) fn prune(dir: &Path) -> io::Result<()> {
    prune_to(dir, TOTAL_LIMIT)
}

fn prune_to(dir: &Path, limit: u64) -> io::Result<()> {
    let mut files = snapshots(dir, true)?;
    let mut total = files.iter().map(|f| f.bytes).sum::<u64>();
    files.sort_unstable_by_key(|f| f.modified);
    for file in files {
        if total <= limit {
            break;
        }
        if file.dir != dir {
            remove(&file.dir, file.part)?;
            total -= file.bytes;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn test_dirs() -> [PathBuf; 2] {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let root = std::env::var_os("SAMP_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let servers = root
        .join(format!(
            "snapshot-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
        .join("servers");
    ["127.0.0.1_7777", "__1_7778"].map(|host| servers.join(host).join("cache"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_partition_rejects_moved_and_damaged_snapshots() {
        let [a, b] = test_dirs();
        assert_eq!(load(&a, 0).unwrap(), Vec::<u8>::new());
        assert!(!a.exists());
        save(&a, 0, b"first").unwrap();
        save(&a, 0, b"second").unwrap();
        assert_eq!(load(&a, 0).unwrap(), b"second");
        assert_eq!(fs::read_dir(&a).unwrap().count(), 1);
        let path = a.join(filename(0));
        let mut bytes = fs::read(&path).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(b.join(filename(0)), &bytes).unwrap();
        fs::write(a.join(filename(15)), &bytes).unwrap();
        assert!(load(&b, 0).is_err());
        assert!(load(&a, 15).is_err());
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&path, bytes).unwrap();
        assert!(load(&a, 0).is_err());
        save(&a, 0, b"recovered").unwrap();
        assert_eq!(load(&a, 0).unwrap(), b"recovered");
        clear(&a, true).unwrap();
    }

    #[test]
    fn partition_limits_before_read_write_and_decompression() {
        let [a, _] = test_dirs();
        assert!(save(&a, PARTS, b"invalid").is_err());
        let oversized = vec![1; PLAIN_LIMIT + 1];
        assert!(save(&a, 0, &oversized).is_err());
        assert!(!a.exists());
        fs::create_dir_all(&a).unwrap();
        let path = a.join(filename(0));
        fs::File::create(&path)
            .unwrap()
            .set_len(FILE_LIMIT as u64 + 1)
            .unwrap();
        assert!(load(&a, 0).is_err());
        let mut payload = binding(&a, 0).unwrap();
        payload.extend(compress_to_vec_zlib(&oversized, 1));
        fs::write(&path, protect_cache(&payload, true).unwrap()).unwrap();
        assert!(load(&a, 0).is_err());
        clear(&a, false).unwrap();
    }

    #[test]
    fn usage_and_pruning_preserve_active_partitions_and_unrelated_files() {
        let [a, b] = test_dirs();
        let unrelated = a.parent().unwrap().parent().unwrap().join("notes/cache");
        for dir in [&a, &b, &unrelated] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join(filename(0)), b"abc").unwrap();
            fs::write(dir.join(filename(15)), b"x").unwrap();
        }
        let other = a.join(filename(PARTS));
        fs::write(&other, b"other").unwrap();
        assert_eq!(usage(&a).unwrap(), (4, 8));
        prune_to(&a, 3).unwrap();
        assert_eq!(usage(&a).unwrap(), (4, 4));
        fs::write(b.join(filename(3)), b"old").unwrap();
        clear(&a, false).unwrap();
        assert_eq!(usage(&a).unwrap(), (0, 3));
        clear(&a, true).unwrap();
        assert_eq!(usage(&a).unwrap(), (0, 0));
        assert!(other.exists());
        assert!(unrelated.join(filename(0)).exists());
    }
}
