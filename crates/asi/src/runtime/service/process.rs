//! Worker executable extraction, process creation and Windows job lifetime.
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::os::windows::process::CommandExt;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::Command,
    ptr::null,
    sync::mpsc::{self, SyncSender},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};
#[cfg(test)]
use std::{process::Stdio, time::Duration};
#[cfg(test)]
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

pub(super) const BIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/worker.bin"));
// A 32-bit process with a large address space can get a thread stack
// above 2 GiB. Some process creation callbacks sign-extend stack arguments
// on the way to 64-bit Windows. Keep launches on one early, checked stack.
type Launch = (Command, SyncSender<std::io::Result<std::process::Child>>);
static LAUNCHER: std::sync::OnceLock<Option<SyncSender<Launch>>> = std::sync::OnceLock::new();

fn compatible_stack() -> bool {
    let marker = 0u8;
    std::ptr::addr_of!(marker) as usize <= i32::MAX as usize
}

fn start_launcher() -> Option<SyncSender<Launch>> {
    // Smaller reservations can fit where a full default stack cannot.
    for size in [1024 * 1024, 512 * 1024, 256 * 1024] {
        let (tx, rx) = mpsc::sync_channel::<Launch>(2);
        let (ready, status) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("samp-worker-launch".into())
            .stack_size(size)
            .spawn(move || {
                if !compatible_stack() || ready.send(()).is_err() {
                    return;
                }
                while let Ok((mut command, reply)) = rx.recv() {
                    if let Err(mpsc::SendError(Ok(mut child))) = reply.send(command.spawn()) {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            });
        if thread.is_ok() && status.recv().is_ok() {
            return Some(tx);
        }
    }
    None
}

pub fn prepare_launcher() {
    LAUNCHER.get_or_init(start_launcher);
}

pub(super) fn launch_worker(mut cmd: Command) -> Option<std::process::Child> {
    match LAUNCHER.get() {
        Some(Some(queue)) => {
            let (reply, result) = mpsc::sync_channel(0);
            queue.send((cmd, reply)).ok()?;
            result.recv().ok()?.ok()
        }
        // Standalone tests and preview do not install a permanent thread.
        None => cmd.spawn().ok(),
        Some(None) if compatible_stack() => cmd.spawn().ok(),
        Some(None) => None,
    }
}

#[test]
fn launcher_reuses_checked_stack_and_preserves_pipes() {
    let queue = start_launcher().expect("compatible worker launch stack");
    for _ in 0..2 {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.arg("--list")
            .stdout(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let (reply, result) = mpsc::sync_channel(0);
        queue.send((cmd, reply)).unwrap();
        let child = result
            .recv_timeout(Duration::from_secs(10))
            .unwrap()
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("launcher_reuses_checked_stack"));
    }
}

pub(super) struct Job(pub(super) HANDLE);
// Kernel job handles are process-wide. Arc keeps the handle valid across assignment.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Job {
    pub(super) fn new() -> Option<Self> {
        unsafe {
            let job = Self(CreateJobObjectW(null(), null()));
            if job.0.is_null() {
                std::mem::forget(job);
                return None;
            }
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            (SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&info) as u32,
            ) != 0)
                .then_some(job)
        }
    }
}
const MAX_WORKER_SIZE: usize = 8 << 20;

pub(super) fn cleanup_workers(root: &std::path::Path, current: &std::path::Path) {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(id) = name
            .strip_prefix("runtime-")
            .and_then(|s| s.strip_suffix(".exe"))
        else {
            continue;
        };
        if path == current
            || id.len() != 16
            || !id.bytes().all(|b| b.is_ascii_hexdigit())
            || !entry.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        // Skip busy files and retry on the next launch.
        let Ok(file) = fs::OpenOptions::new().read(true).share_mode(0).open(&path) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file
            .take(MAX_WORKER_SIZE as u64 + 1)
            .read_to_end(&mut bytes)
            .is_ok()
            && bytes.len() <= MAX_WORKER_SIZE
            && bytes.starts_with(b"MZ")
            && &format!("{:x}", Sha256::digest(&bytes))[..16] == id
        {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn unpack(root: &std::path::Path) -> Option<PathBuf> {
    static EXTRACTION: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = EXTRACTION.lock().ok()?;
    fs::create_dir_all(root).ok()?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(BIN, MAX_WORKER_SIZE).ok()?;
    let hash = format!("{:x}", Sha256::digest(&bytes));
    let path = root.join(format!("runtime-{}.exe", &hash[..16]));
    let matches = |file: &std::path::Path| {
        use std::io::Read;
        let Ok(input) = fs::File::open(file) else {
            return false;
        };
        let mut reader = BufReader::new(input);
        let mut buf = [0; 8192];
        for chunk in bytes.chunks(buf.len()) {
            let block = &mut buf[..chunk.len()];
            if reader.read_exact(block).is_err() || block != chunk {
                return false;
            }
        }
        reader.fill_buf().is_ok_and(|tail| tail.is_empty())
    };
    if matches(&path) {
        return Some(path);
    }
    // Ignore stale partial files. Only remove a file this call created.
    for attempt in 0..16 {
        let temp = path.with_extension(format!("{}.{attempt}.tmp", std::process::id()));
        let mut file = match fs::File::create_new(&temp) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => break,
        };
        let written = file.write_all(&bytes).and_then(|_| file.sync_all()).is_ok();
        drop(file);
        if !written || !matches(&temp) || fs::rename(&temp, &path).is_err() {
            let _ = fs::remove_file(&temp);
        }
        break;
    }
    // A different game process may have published the same worker first.
    matches(&path).then_some(path)
}
