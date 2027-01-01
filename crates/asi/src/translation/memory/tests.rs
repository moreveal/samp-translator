//! Exercise the real session, DPAPI, query pipeline and worker pipes in isolated server roots.
use super::*;
use crate::{
    contract::{Batch, BatchResult, ReadyRow, Reply, Role},
    pipeline::{Output, render},
    service::{
        Service,
        tests::{ready_llm, ready_service},
    },
};
use samp_text::Page;
use std::time::{SystemTime, UNIX_EPOCH};

fn document(text: &str) -> Document {
    Document::new(text.as_bytes(), Page::Utf8, &[]).unwrap()
}
fn wait_until(ready: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        tick();
        if ready() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "cache worker did not respond"
        );
        thread::sleep(Duration::from_millis(1));
    }
}
fn attach(dir: &Path) -> Connection {
    let root = dir.ancestors().nth(3).unwrap();
    let guard = connect(Some(root), Some("127.0.0.1:7777".parse().unwrap()));
    wait_until(|| with(|s| s.stats[5] == 2) == Some(true));
    guard
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn large_answers_fill_and_reopen_all_partitions() {
    // Vary the payload to exercise compression on large, distinct fields.
    fn answer(mut state: u64) -> String {
        let mut text = String::with_capacity(8000);
        for _ in 0..8000 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            text.push(char::from(b'a' + ((state >> 32) % 26) as u8));
        }
        text
    }
    fn id(i: u64, p: u8) -> Key {
        let mut k = [p; 32];
        k[1..9].copy_from_slice(&i.to_le_bytes());
        k
    }
    let [dir, _] = disk::test_dirs();
    let mut saved = 0;
    for p in 0..disk::PARTS {
        let mut b = book::Book::default();
        for i in 0..300u64 {
            let value = answer(300 * u64::from(p) + i);
            for t in [10, 20, 30] {
                assert!(b.record(id(i, p), &value, 30 * i + t));
            }
        }
        saved += b.len();
        disk::save(&dir, p, &b.encode()).unwrap();
    }
    let started = Instant::now();
    let mut read = 0;
    for p in 0..disk::PARTS {
        let mut b = book::Book::restore(&disk::load(&dir, p).unwrap(), 9030).unwrap();
        read += b.index().count();
        assert!(b.get(&id(0, p), 9030).is_none());
        assert_eq!(
            b.get(&id(299, p), 9030).unwrap(),
            answer(300 * u64::from(p) + 299)
        );
    }
    assert_eq!(read, saved);
    assert!((3800..4800).contains(&read));
    let bytes = disk::usage(&dir).unwrap().0;
    println!(
        "Cache stress, 4800 inputs of 8000 bytes, {read} retained, {bytes} bytes, reload {:?}",
        started.elapsed()
    );
    disk::clear(&dir, false).unwrap();
}
fn key(worker: &Service, surface: u16, source: &str, query: &str) -> Key {
    scope::Scope::new(surface, worker.field, &document(source))
        .unwrap()
        .key(&worker.memory_route, worker.memory_llm(), query)
        .unwrap()
}
fn seed(dir: &Path, k: Key, text: &str) {
    let p = part(&k) as u8;
    let time = now();
    let mut b = book::Book::restore(&disk::load(dir, p).unwrap(), time).unwrap();
    for stamp in [time - 30, time - 20, time - 10] {
        assert!(b.record(k, text, stamp));
    }
    disk::save(dir, p, &b.encode()).unwrap();
}
fn act(action: u32) -> [u32; 6] {
    let mut stats = [0; 6];
    assert_eq!(unsafe { translation_cache(action, stats.as_mut_ptr()) }, 1);
    assert_eq!(stats[5], 1);
    wait_until(|| MENU.lock().unwrap().stats[5] == 2);
    MENU.lock().unwrap().stats
}

// Exercise the real random process marker. Reopening the same file within
// one process must never count as a second independent launch.
#[test]
fn independent_processes_promote_then_reuse_the_same_translation() {
    const ROOT: &str = "SAMP_TEST_MEMORY_RUN_DIR";
    const PASS: &str = "SAMP_TEST_MEMORY_PASS";
    if let Some(path) = std::env::var_os(ROOT) {
        let run: u8 = std::env::var(PASS).unwrap().parse().unwrap();
        let _session = attach(Path::new(&path));
        let (mut llm, requests, replies) = ready_llm(8);
        let doc = document("Usa /adquirirlicencia");
        let translation = "Введи /adquirirlicencia";
        let output = render(&doc, &mut llm, 8, false);
        if run == 3 {
            assert_eq!(output.tagged(0).as_deref(), Some(translation));
            assert_eq!(llm.admitted, 0);
            assert!(requests.try_recv().is_err());
            assert_eq!(with(|s| s.stats[3]), Some(1));
            return;
        }
        assert!(matches!(output, Output::Pending));
        assert!(llm.poll());
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(batch.items, ["Usa /adquirirlicencia"]);
        replies
            .send(
                serde_json::to_string(&BatchResult {
                    id: batch.id,
                    commands: vec![],
                    fields: None,
                    replies: vec![Reply {
                        status: 2,
                        text: translation.into(),
                        ..Default::default()
                    }],
                })
                .unwrap(),
            )
            .unwrap();
        assert!(llm.poll());
        for _ in 0..600 {
            assert_eq!(
                render(&doc, &mut llm, 8, false).tagged(0).as_deref(),
                Some(translation)
            );
        }
        assert_eq!(llm.admitted, 1);
        return;
    }
    let [dir, _] = disk::test_dirs();
    for pass in 1..=3 {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "memory::tests::independent_processes_promote_then_reuse_the_same_translation",
            ])
            .env(ROOT, &dir)
            .env(PASS, pass.to_string())
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "launch {pass} failed: {} {}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        assert!(disk::usage(&dir).unwrap().0 > 0);
        let count: usize = (0..disk::PARTS)
            .map(|p| {
                book::Book::restore(&disk::load(&dir, p).unwrap(), now())
                    .unwrap()
                    .len()
            })
            .sum();
        assert_eq!(count, usize::from(pass >= 2));
    }
}

#[test]
fn restored_answers_replay_live_values_and_cpu_never_sends_a_warm_query() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let (mut cpu, requests, _replies) = ready_service(false);
    let k = key(&cpu, 8, "Saldo: $10", "Saldo:");
    seed(&dir, k, "Баланс:");
    let session = attach(&dir);
    for value in 1..=10_000 {
        let doc = document(&format!("Saldo: {{FFD700}}${value}"));
        let shown = render(&doc, &mut cpu, 8, false).tagged(0xFFFFFF).unwrap();
        assert_eq!(shown, format!("Баланс: {{FFD700}}${value}"));
    }
    assert_eq!(cpu.admitted, 0);
    assert!(requests.try_recv().is_err());
    assert!(cpu.cache.is_empty());
    assert!(matches!(
        render(&document("Saldo: $2"), &mut cpu, 64, true),
        Output::Pending
    ));
    assert!(requests.try_recv().is_ok());
    drop(session);
    let b = book::Book::restore(&disk::load(&dir, part(&k) as u8).unwrap(), now()).unwrap();
    assert_eq!(b.len(), 1);
}

#[test]
fn warm_dialog_sends_only_new_cells_with_the_original_heading() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let (mut llm, requests, _replies) = ready_llm(2);
    let title = Field {
        document: 1,
        role: Role::Title,
        row: 0,
        column: 0,
    };
    let cell = Field {
        role: Role::Cell,
        ..title
    };
    let _dialog = dialog(
        [
            (Some(title), &b"Vehiculos"[..]),
            (Some(cell), &b"Motor"[..]),
        ]
        .into_iter(),
    );
    llm.field = Some(title);
    seed(&dir, key(&llm, 2, "Vehiculos", "Vehiculos"), "Транспорт");
    let _session = attach(&dir);
    assert_eq!(
        render(&document("Vehiculos"), &mut llm, 2, false)
            .tagged(0)
            .unwrap(),
        "Транспорт"
    );
    llm.field = Some(cell);
    assert!(matches!(
        render(&document("Motor"), &mut llm, 2, false),
        Output::Pending
    ));
    assert!(llm.poll());
    let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    assert_eq!(batch.items, ["Motor"]);
    assert_eq!(batch.context.len(), 1);
    assert_eq!(batch.context[0].text, "Vehiculos");
    assert_eq!(batch.context[0].field, Some(title));
}

#[test]
fn llm_only_detaches_complete_numeric_fields_and_never_uses_changed_commands() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let (mut llm, requests, _replies) = ready_llm(8);
    seed(&dir, key(&llm, 8, "Saldo: $200", "Saldo:"), "Баланс:");
    seed(&dir, key(&llm, 8, "Usa /motor", "Usa /motor"), "Введи /eng");
    let _session = attach(&dir);
    for price in ["$100", "$4,127", "-$59"] {
        let shown = render(&document(&format!("Saldo: {price}")), &mut llm, 8, false);
        assert_eq!(shown.tagged(0).unwrap(), format!("Баланс: {price}"));
    }
    for source in ["Quedan: 2 minutos", "Quedan 5 minutos", "Usa /motor"] {
        assert!(matches!(
            render(&document(source), &mut llm, 8, false),
            Output::Pending
        ));
    }
    assert!(llm.poll());
    let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    assert_eq!(
        batch.items,
        ["Quedan: 2 minutos", "Quedan 5 minutos", "Usa /motor"]
    );
}

#[test]
fn opt_out_and_clear_isolate_servers_and_reject_late_results() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, other] = disk::test_dirs();
    let (cpu, _, _) = ready_service(false);
    let k = key(&cpu, 4, "Puerta", "Puerta");
    for d in [&dir, &other] {
        seed(d, k, "Дверь");
    }
    let session = attach(&dir);
    let frame = frame(4, &document("Puerta"), None, false);
    let old = ticket(&cpu.memory_route, false, None, "Puerta").unwrap();
    drop(frame);
    assert!(matches!(old.lookup(), Lookup::Hit(_)));
    assert_eq!(act(2)[0], 0);
    assert!(matches!(old.lookup(), Lookup::Miss));
    drop(session);
    let _session = attach(&dir);
    assert_eq!(with(|s| s.stats[0]), Some(0));
    assert_eq!(act(1)[4], 1);
    assert_eq!(act(3)[4], 0);
    old.record("Старое", false);
    assert_eq!(disk::usage(&dir).unwrap().0, 0);
    assert!(disk::usage(&other).unwrap().0 > 0);
    assert_eq!(act(4)[2], 0);
}

#[test]
fn a_retracted_streamed_row_never_becomes_a_disk_candidate() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let (mut llm, requests, replies) = ready_llm(8);
    let session = attach(&dir);
    let doc = document("Puerta");
    assert!(matches!(render(&doc, &mut llm, 8, false), Output::Pending));
    assert!(llm.poll());
    let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    let early = ReadyRow {
        id: batch.id,
        index: 0,
        text: "Дверь".into(),
    };
    replies
        .send(format!("ROW {}", serde_json::to_string(&early).unwrap()))
        .unwrap();
    assert!(llm.poll());
    assert_eq!(render(&doc, &mut llm, 8, false).tagged(0).unwrap(), "Дверь");
    replies
        .send(
            serde_json::to_string(&BatchResult {
                id: batch.id,
                commands: vec![],
                fields: None,
                replies: vec![Reply {
                    status: 12,
                    ..Default::default()
                }],
            })
            .unwrap(),
        )
        .unwrap();
    assert!(llm.poll());
    drop(session);
    assert_eq!(disk::usage(&dir).unwrap(), (0, 0));
}

#[test]
fn a_large_cold_answer_wakes_the_session_without_issuing_a_translation() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let (mut llm, requests, _replies) = ready_llm(8);
    let src = "ventana ".repeat(1000);
    let source = src.trim();
    let answer = "a".repeat(8000);
    let k = key(&llm, 8, source, source);
    let mut b = book::Book::default();
    let time = now();
    for i in 0..96u8 {
        let mut slot = k;
        slot[10] ^= i;
        for t in [time - 60, time - 45, time - 30] {
            assert!(b.record(slot, &answer, t + u64::from(i > 0) * 10));
        }
    }
    disk::save(&dir, part(&k) as u8, &b.encode()).unwrap();
    let _session = attach(&dir);
    let doc = document(source);
    let before = revision();
    assert!(matches!(render(&doc, &mut llm, 8, false), Output::Pending));
    wait_until(|| revision() > before);
    assert_eq!(
        render(&doc, &mut llm, 8, false).tagged(0).unwrap().len(),
        8000
    );
    assert!(requests.try_recv().is_err());
}
