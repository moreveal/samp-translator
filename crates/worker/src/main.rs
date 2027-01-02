mod cpu;
mod gpu;
mod serbian;
mod storage;

use cpu::{Backend, open_backend};
use std::io::{self, BufRead, Write};

#[path = "../../online.rs"]
mod contract;
mod online;
#[path = "../../languages.rs"]
mod languages;

// The parent opts into empty preview frames. Only completed inference steps
// may emit them. A timer thread would keep a deadlocked decoder alive.
mod progress {
    use std::sync::{OnceLock, atomic::{AtomicU64, Ordering::Relaxed}};
    use std::time::Instant;
    use std::io::{self, Write};

    static START: OnceLock<Instant> = OnceLock::new();
    static LAST: AtomicU64 = AtomicU64::new(0);

    pub fn enable() {
        if std::env::var_os("SAMP_WORKER_PROGRESS").is_some() {
            let _ = START.set(Instant::now());
        }
    }

    pub fn step() {
        let Some(start) = START.get() else { return };
        let now = start.elapsed().as_millis() as u64;
        let last = LAST.load(Relaxed);
        if now.saturating_sub(last) >= 1000
            && LAST.compare_exchange(last, now, Relaxed, Relaxed).is_ok()
        {
            let mut out = io::stdout().lock();
            let _ = out.write_all(b"\t\n").and_then(|_| out.flush());
        }
    }
}

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let root = std::path::PathBuf::from(args.next().ok_or("missing cache")?);
    let pair = args
        .next()
        .ok_or("missing route")?
        .into_string()
        .map_err(|_| "invalid route")?;
    let start = std::time::Instant::now();
    let mode = args.next().unwrap_or_default();
    let legacy = args.next().filter(|v| v == "--import-models")
        .and_then(|_| args.next()).map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute() && p != &root);
    if pair == "gpu-check" {
        std::process::exit(if gpu::driver().is_ok() { 0 } else { 42 });
    }
    if pair == "online" {
        return online::run(&root, mode == "batch");
    }
    if pair == "madlad" {
        return gpu::run(&root, mode == "install", legacy.as_deref()).inspect_err(|e| println!("ERROR {e}"));
    }
    let backend = open_backend(
        &root,
        &pair,
        if mode == "beam3" || mode == "offline-beam3" { 3 } else { 1 },
        mode == "offline" || mode == "offline-beam3",
        legacy.as_deref(),
    )?;
    let latin = pair.ends_with("-sr");
    let bench = std::env::var_os("SAMP_BENCH").is_some();
    if bench {
        eprintln!("load {:?}", start.elapsed());
    }
    progress::enable();
    println!("READY");
    io::stdout().flush().unwrap();
    for line in io::stdin().lock().lines().map_while(Result::ok) {
        let start = std::time::Instant::now();
        if let Some(frame) = line.strip_prefix('\x1d') {
            run_group(&backend, frame, latin)?;
            continue;
        }
        let out = if let Some(source) = line.strip_prefix('\x1e') {
            backend.aligned(source).unwrap_or_default()
        } else if let Some(source) = line.strip_prefix('\t') {
            let mut emit = |snapshot: &str| {
                if !snapshot.is_empty() && !snapshot.contains(['\n', '\r', '\t', '\0']) {
                    if latin {
                        println!("\t{}", serbian::latin(snapshot));
                    } else {
                        println!("\t{snapshot}");
                    }
                    let _ = io::stdout().flush();
                }
            };
            backend.translate(source, Some(&mut emit))
        } else {
            backend.translate(&line, None)
        };
        let out = if latin { serbian::latin(&out) } else { out };
        println!("{}", out.replace(['\n', '\r', '\0'], " "));
        io::stdout().flush().unwrap();
        if bench {
            eprintln!("translate {:?}", start.elapsed());
        }
    }
    Ok(())
}

// Each lane uses the same immutable model as the single-request path.
// The parent grants one lane per item, accounting for other active routes.
fn run_group(backend: &(impl Backend + Sync), frame: &str, latin: bool) -> Result<(), String> {
    let (sequence, tasks): (u64, Vec<String>) = serde_json::from_str(frame).map_err(|_| "invalid CPU group")?;
    if tasks.is_empty() {
        return Err("invalid CPU concurrency".into());
    }
    let run = |index: usize, source: &str| {
        let out = match source.strip_prefix('\x1e') {
            Some(runs) => backend.aligned(runs).unwrap_or_default(),
            None => backend.translate(source, None),
        };
        let out = if latin { serbian::latin(&out) } else { out };
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "\x1d{}", serde_json::to_string(&(sequence, index, out)).unwrap())
            .and_then(|_| stdout.flush()).map_err(|e| e.to_string())
    };
    std::thread::scope(|scope| {
        let lanes = std::thread::available_parallelism().map_or(1, usize::from);
        let mut threads = Vec::new();
        for (i, source) in tasks.iter().enumerate().skip(1) {
            let run = &run;
            if i < lanes && let Ok(handle) = std::thread::Builder::new()
                .spawn_scoped(scope, move || run(i, source)) {
                threads.push(handle);
            } else {
                run(i, source)?;
            }
        }
        run(0, &tasks[0])?;
        for handle in threads {
            handle.join().map_err(|_| "CPU translation failed")??;
        }
        Ok(())
    })
}
