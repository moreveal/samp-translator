//! Optional private x64 runtime. No system-wide installation or PATH changes.
mod links;

use sentencepiece_rs::SentencePieceProcessor;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows_sys::Win32::{Storage::FileSystem::GetDiskFreeSpaceExW, System::LibraryLoader::*};
const BRIDGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bridge.dll"));
type Result<T> = std::result::Result<T, String>;
fn fail(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn event(line: impl std::fmt::Display) {
    println!("{line}");
    let _ = io::stdout().flush();
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
pub fn driver() -> Result<()> {
    unsafe {
        let dll = LoadLibraryExW(
            wide(Path::new("nvcuda.dll")).as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        if dll.is_null() {
            return Err("driver".into());
        }
        let init: unsafe extern "system" fn(u32) -> i32 =
            std::mem::transmute(GetProcAddress(dll, c"cuInit".as_ptr().cast()).ok_or("driver")?);
        let attr: unsafe extern "system" fn(*mut i32, i32, i32) -> i32 = std::mem::transmute(
            GetProcAddress(dll, c"cuDeviceGetAttribute".as_ptr().cast()).ok_or("driver")?,
        );
        let memory: unsafe extern "system" fn(*mut usize, i32) -> i32 = std::mem::transmute(
            GetProcAddress(dll, c"cuDeviceTotalMem_v2".as_ptr().cast()).ok_or("driver")?,
        );
        let (mut major, mut total) = (0, 0usize);
        if init(0) != 0
            || attr(&mut major, 75, 0) != 0
            || major < 7
            || memory(&mut total, 0) != 0
            || total < 4usize << 30
        {
            return Err("driver".into());
        }
    }
    Ok(())
}
#[derive(Clone, Copy)]
struct File {
    name: &'static str,
    size: u64,
    hash: &'static str,
    source: &'static str,
}
fn files() -> Vec<File> {
    include_str!("../gpu/files.txt")
        .lines()
        .map(|l| {
            let mut f = l.split_whitespace();
            File {
                name: f.next().unwrap(),
                size: f.next().unwrap().parse().unwrap(),
                hash: f.next().unwrap(),
                source: f.next().unwrap(),
            }
        })
        .collect()
}
fn size(p: &str) -> u64 {
    fs::metadata(p).map_or(0, |m| m.len())
}
impl File {
    fn valid(self, path: &str) -> bool {
        if size(path) != self.size {
            return false;
        }
        let Ok(mut file) = fs::File::open(path) else {
            return false;
        };
        let mut sha = Sha256::new();
        let mut buf = vec![0; 1024 * 1024];
        loop {
            match file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => sha.update(&buf[..n]),
                Err(_) => return false,
            }
        }
        format!("{:x}", sha.finalize()) == self.hash
    }
    fn part(self) -> String {
        format!("{}.part", self.name)
    }
    fn finish(self) -> Result<()> {
        let part = self.part();
        if !self.valid(&part) {
            let _ = fs::remove_file(part);
            return Err("checksum".into());
        }
        fs::rename(part, self.name).map_err(fail)
    }
    fn download(self, done: u64, total: u64, allow: bool) -> Result<()> {
        if !allow {
            return Err("missing".into());
        }
        let part = self.part();
        if size(&part) == self.size && self.valid(&part) {
            return self.finish();
        }
        if size(&part) >= self.size {
            fs::remove_file(&part).map_err(fail)?;
        }
        let curl = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("system")?)
            .join("System32/curl.exe");
        for attempt in 0..2 {
            let resume = size(&part) > 0;
            let mut cmd = Command::new(&curl);
            cmd.args([
                "-q",
                "--fail",
                "--silent",
                "--location",
                "--proto",
                "=https",
                "--proto-redir",
                "=https",
                "--connect-timeout",
                "15",
                "--speed-limit",
                "1024",
                "--speed-time",
                "45",
                "--retry",
                "2",
            ]);
            if resume {
                cmd.args(["-C", "-"]);
            }
            let mut child = cmd
                .args(["-o", &part, self.source])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x08000000)
                .spawn()
                .map_err(fail)?;
            let status = loop {
                let bytes = size(&part);
                if bytes > self.size {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("checksum".into());
                }
                event(format!("BYTES {} {total}", done + bytes));
                if let Some(s) = child.try_wait().map_err(fail)? {
                    break s;
                }
                std::thread::sleep(Duration::from_millis(350));
            };
            if status.success() {
                return self.finish();
            }
            if attempt == 0 && resume && matches!(status.code(), Some(33 | 36)) {
                fs::remove_file(&part).map_err(fail)?;
                continue;
            }
            break;
        }
        Err("network".into())
    }
}
fn install(allow: bool) -> Result<()> {
    let manifest = files();
    let mut needed = Vec::new();
    let mut space = 0;
    for file in manifest
        .iter()
        .copied()
        .filter(|x| !x.name.ends_with(".zip"))
    {
        if !file.valid(file.name) {
            space += file.size.saturating_sub(size(&file.part()));
            needed.push(file);
        }
    }
    let downloads: Vec<_> = manifest
        .iter()
        .copied()
        .filter(|f| {
            f.source.starts_with("https://")
                && needed.iter().any(|entry| {
                    entry.name == f.name
                        || entry
                            .source
                            .strip_prefix('@')
                            .is_some_and(|p| p.starts_with(f.name))
                })
                && !f.valid(f.name)
        })
        .collect();
    let total = downloads.iter().map(|x| x.size).sum::<u64>();
    space += downloads
        .iter()
        .filter(|x| x.name.ends_with(".zip"))
        .map(|x| x.size.saturating_sub(size(&x.part())))
        .sum::<u64>();
    let mut free = 0u64;
    if unsafe {
        GetDiskFreeSpaceExW(
            wide(Path::new(".")).as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
        || free < space + 16 * 1024 * 1024
    {
        return Err("space".into());
    }
    let mut done = 0;
    for f in downloads {
        f.download(done, total, allow)?;
        done += f.size;
    }
    event("VERIFY");
    for f in needed {
        if let Some((zip, member)) = f.source.strip_prefix('@').and_then(|s| s.split_once('/')) {
            let mut archive =
                zip::ZipArchive::new(fs::File::open(zip).map_err(fail)?).map_err(fail)?;
            let mut file = archive.by_name(member).map_err(fail)?;
            if file.size() != f.size {
                return Err("checksum".into());
            }
            io::copy(&mut file, &mut fs::File::create(f.part()).map_err(fail)?).map_err(fail)?;
            f.finish()?;
        }
    }
    for f in manifest.iter().filter(|f| f.name.ends_with(".zip")) {
        let _ = fs::remove_file(f.name);
    }
    if BRIDGE.is_empty() {
        return Err("bridge".into());
    }
    if fs::read("bridge.dll").ok().as_deref() != Some(BRIDGE) {
        fs::write("bridge.tmp", BRIDGE).map_err(fail)?;
        fs::rename("bridge.tmp", "bridge.dll").map_err(fail)?;
    }
    Ok(())
}

type Emit = extern "C" fn(*mut Tokens, *const u8, usize, bool);
type Infer = unsafe extern "C" fn(*const u8, usize, *mut Tokens, Emit, bool) -> bool;
struct Tokens {
    preview: bool,
    latin: bool,
    partial: Vec<String>,
    output: Vec<String>,
    sp: std::sync::Arc<SentencePieceProcessor>,
}
extern "C" fn emit(ctx: *mut Tokens, ptr: *const u8, len: usize, live: bool) {
    crate::progress::step();
    let state = unsafe { &mut *ctx };
    if live && !state.preview {
        return;
    }
    let Ok(s) = std::str::from_utf8(unsafe { std::slice::from_raw_parts(ptr, len) }) else {
        return;
    };
    if live {
        if s.starts_with('▁')
            && !state.partial.is_empty()
            && let Ok(text) = state.sp.decode(&state.partial)
            && !text.is_empty()
            && !text.chars().any(char::is_control)
        {
            let text = if state.latin { crate::serbian::latin(&text) } else { text };
            event(format!("\t{text}"));
        }
        state.partial.push(s.into());
    } else {
        state.output.push(s.into());
    }
}
struct Runtime {
    infer: Infer,
    score: Option<links::Score>,
    release: unsafe extern "C" fn(),
}

impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { (self.release)() }
    }
}

fn load() -> Result<Runtime> {
    unsafe {
        let dir = std::env::current_dir().map_err(fail)?;
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS);
        if AddDllDirectory(wide(&dir).as_ptr()).is_null() {
            return Err("library".into());
        }
        for name in [
            "cudart64_12.dll",
            "cublasLt64_12.dll",
            "cublas64_12.dll",
            "libiomp5md.dll",
            "ctranslate2.dll",
            "bridge.dll",
        ] {
            let handle = LoadLibraryExW(
                wide(&dir.join(name)).as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if handle.is_null() {
                return Err(format!("library {name} {}", io::Error::last_os_error()));
            }
            if name == "bridge.dll" {
                let init: unsafe extern "C" fn() -> bool = std::mem::transmute(
                    GetProcAddress(handle, c"init_model".as_ptr().cast()).ok_or("bridge")?,
                );
                let release: unsafe extern "C" fn() = std::mem::transmute(
                    GetProcAddress(handle, c"release_model".as_ptr().cast()).ok_or("bridge")?,
                );
                let infer: Infer = std::mem::transmute(
                    GetProcAddress(handle, c"infer".as_ptr().cast()).ok_or("bridge")?,
                );
                let score = GetProcAddress(handle, c"score_pairs".as_ptr().cast())
                    .map(|f| std::mem::transmute::<_, links::Score>(f));
                if !init() {
                    return Err("gpu".into());
                }
                return Ok(Runtime {
                    infer,
                    score,
                    release,
                });
            }
        }
        Err("bridge".into())
    }
}
pub fn run(root: &Path, allow: bool, legacy: Option<&Path>) -> Result<()> {
    let stdin = io::stdin();
    let mut line = String::new();
    if stdin.read_line(&mut line).map_err(fail)? == 0 || line.trim() != "START" {
        return Err("start".into());
    }
    driver()?;
    let dir = root.join("madlad-v1");
    fs::create_dir_all(&dir).map_err(fail)?;
    std::env::set_current_dir(&dir).map_err(fail)?;
    let _guard = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(".lock")
        .map_err(fail)?;
    _guard.try_lock().map_err(fail)?;
    if let Some(old) = legacy {
        let from = old.join("madlad-v1");
        for file in files() {
            if !file.name.ends_with(".zip") && !file.valid(file.name) {
                let _ = crate::storage::import(&from, Path::new("."), file.name, file.size, file.hash);
            }
        }
    }
    install(allow)?;
    let runtime = load()?;
    let infer = runtime.infer;
    let sp = std::sync::Arc::new(SentencePieceProcessor::open("spiece.model").map_err(fail)?);
    let translate = |lang: &str, source: &str, live: bool| -> Result<String> {
        if lang.len() != 2 || !lang.bytes().all(|c| c.is_ascii_lowercase()) || source.len() > 4096 {
            return Err("request".into());
        }
        let mut input = sp.encode(&format!("<2{lang}> {source}")).map_err(fail)?;
        input.push("</s>".into());
        let bytes = input.join("\0") + "\0";
        let mut tokens = Tokens {
            preview: live,
            latin: lang == "sr",
            partial: vec![],
            output: vec![],
            sp: sp.clone(),
        };
        if !unsafe { infer(bytes.as_ptr(), bytes.len(), &mut tokens, emit, live) } {
            return Err("infer".into());
        }
        let text = sp.decode(&tokens.output).map_err(fail)?;
        if text.chars().any(char::is_control) {
            return Ok(String::new());
        }
        Ok(text)
    };
    let start = Instant::now();
    if translate("en", "Проверка связи.", false)?.trim().is_empty() {
        return Err("infer".into());
    }
    event(format!("WARM {}", start.elapsed().as_millis()));
    crate::progress::enable();
    event("READY");
    loop {
        line.clear();
        if stdin.read_line(&mut line).map_err(fail)? == 0 {
            break;
        }
        let mut fields = line.trim_end_matches(['\r', '\n']).splitn(3, '\t');
        let lang = fields.next().ok_or("request")?;
        let mode = fields.next().ok_or("request")?;
        let input = fields.next().ok_or("request")?;
        let publish = |text: String| {
            event(if lang == "sr" { crate::serbian::latin(&text) } else { text });
        };
        if let Some(marked) = input.strip_prefix('\x1e') {
            let (segments, cached) = marked
                .split_once('\t')
                .map_or((marked, None), |(s, t)| (s, Some(t)));
            let Some(source) = links::source(segments, mode, lang) else {
                event("");
                continue;
            };
            let target = match cached {
                Some(t) if t.len() <= 1024 && !t.chars().any(char::is_control) => t.to_owned(),
                Some(_) => {
                    event("");
                    continue;
                }
                None => translate(lang, &source, false)?,
            };
            let runs = runtime.score.and_then(|score| {
                links::transfer(&sp, score, mode, lang, segments, &source, &target)
            });
            publish(runs.unwrap_or_else(|| format!("32:{target}")));
        } else if matches!(mode, "0" | "1") && !input.chars().any(char::is_control) {
            publish(translate(lang, input, mode == "1")?);
        } else {
            event("");
        }
    }
    Ok(())
}
