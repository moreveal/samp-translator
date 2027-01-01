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
pub(super) fn wait_until(mut ready: impl FnMut() -> bool) {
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
pub(super) fn attach(dir: &Path) -> Connection {
    let root = dir.ancestors().nth(3).unwrap();
    let guard = connect(Some(root), Some("127.0.0.1:7777".parse().unwrap()));
    wait_until(|| with(|s| s.stats[5] == 2) == Some(true));
    guard
}
fn request_again(text: &str) {
    browser::tests::retry(text);
    tick();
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
pub(super) fn seed(dir: &Path, k: Key, text: &str) {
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
        if run >= 2 {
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
        assert_eq!(count, 1);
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
    old.record("Puerta", "Старое", false);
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

fn complete(replies: &mpsc::Sender<String>, batch: &Batch, texts: &[&str]) {
    replies
        .send(
            serde_json::to_string(&BatchResult {
                id: batch.id,
                commands: vec![],
                fields: None,
                replies: texts
                    .iter()
                    .map(|text| Reply {
                        status: 2,
                        text: text.to_string(),
                        ..Default::default()
                    })
                    .collect(),
            })
            .unwrap(),
        )
        .unwrap();
}

#[test]
fn bound_batch_warms_before_checkpoint_and_reopens_without_crossing_contexts() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    for pass in 0..2 {
        let session = attach(&dir);
        let (mut llm, requests, replies) = ready_llm(8);
        let rows = [document("Banco"), document("Saldo")];
        for doc in &rows {
            assert!(matches!(render(doc, &mut llm, 8, false), Output::Pending));
        }
        assert!(llm.poll());
        if pass == 0 {
            let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
            assert_eq!(batch.items, ["Banco", "Saldo"]);
            complete(&replies, &batch, &["Банк", "Остаток"]);
            assert!(llm.poll());
            llm.reset_decoder();
            for doc in &rows {
                assert!(matches!(render(doc, &mut llm, 8, false), Output::Pending));
            }
            assert!(llm.poll());
        }
        assert_eq!(
            render(&rows[0], &mut llm, 8, false).tagged(0).as_deref(),
            Some("Банк")
        );
        assert!(requests.try_recv().is_err());
        llm.reset_decoder();
        for doc in [&rows[0], &document("Parque")] {
            assert!(matches!(render(doc, &mut llm, 8, false), Output::Pending));
        }
        assert!(llm.poll());
        let next: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(next.items, ["Banco", "Parque"]);
        drop(session);
    }
}

#[test]
fn manual_numeric_correction_revokes_and_recovers_in_session_and_after_restart() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let session = attach(&dir);
    let (mut llm, requests, replies) = ready_llm(8);
    for n in 1..=12 {
        let doc = document(&format!("Puerta #{n}"));
        let shown = render(&doc, &mut llm, 8, false);
        if n == 12 {
            assert_eq!(shown.tagged(0).unwrap(), "Дверь #12");
            assert!(requests.try_recv().is_err());
            request_again("Puerta #12");
            assert!(matches!(render(&doc, &mut llm, 8, false), Output::Pending));
        } else if (4..12).contains(&n) {
            assert_eq!(shown.tagged(0).unwrap(), format!("Дверь #{n}"));
            assert!(requests.try_recv().is_err());
            continue;
        }
        if n != 12 {
            assert!(matches!(shown, Output::Pending));
        }
        assert!(llm.poll());
        if n == 12 {
            break;
        }
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(batch.items, [format!("\x1ePuerta #\x1f{n}")]);
        let text = format!("0:Дверь #\x1f1:{n}");
        complete(&replies, &batch, &[&text]);
        assert!(llm.poll());
        assert_eq!(
            render(&doc, &mut llm, 8, false).tagged(0).unwrap(),
            format!("Дверь #{n}")
        );
    }
    {
        let doc = document("Puerta #12");
        let full: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(full.items, ["Puerta #12"]);
        complete(&replies, &full, &["Вход #12"]);
        assert!(llm.poll());
        assert_eq!(
            render(&doc, &mut llm, 8, false).tagged(0).unwrap(),
            "Вход #12"
        );
    }
    assert!(matches!(
        render(&document("Puerta #4"), &mut llm, 8, false),
        Output::Pending
    ));
    drop(session);
    let _session = attach(&dir);
    let invalid = key(&llm, 8, "Puerta #12", "\x1ePuerta #\x1f12");
    let corrected = key(&llm, 8, "Puerta #12", "Puerta #12");
    assert!(matches!(with(|s| s.lookup(invalid)), Some(Lookup::Miss)));
    assert!(matches!(with(|s|s.lookup(corrected)),Some(Lookup::Hit(v)) if v=="Вход #12"));
}

#[test]
fn same_text_in_another_window_cannot_take_a_late_answer() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let (mut llm, requests, replies) = ready_llm(2);
    let title = Some(Field {
        document: 1,
        role: Role::Title,
        row: 0,
        column: 0,
    });
    llm.field = Some(Field {
        document: 1,
        role: Role::Cell,
        row: 1,
        column: 0,
    });
    let doc = document("Banco");
    {
        let _scope = dialog([(title, &b"Dinero"[..])].into_iter());
        assert!(matches!(render(&doc, &mut llm, 2, false), Output::Pending));
        assert!(llm.poll());
    }
    let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    let _scope = dialog([(title, &b"Parque"[..])].into_iter());
    complete(&replies, &batch, &["Банк"]);
    assert!(llm.poll());
    assert!(matches!(render(&doc, &mut llm, 2, false), Output::Pending));
    assert!(llm.poll());
    let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    complete(&replies, &batch, &["Скамейка"]);
    assert!(llm.poll());
    assert_eq!(
        render(&doc, &mut llm, 2, false).tagged(0).unwrap(),
        "Скамейка"
    );
}

#[test]
fn disk_hits_do_not_raise_confidence_and_manual_retry_survives_restart() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let doc = document("Puerta");
    let (mut llm, requests, replies) = ready_llm(8);
    let k = key(&llm, 8, "Puerta", "Puerta");
    let id = part(&k) as u8;
    let mut b = book::Book::default();
    let stamp = now() - 7 * 86400 + 60;
    assert!(b.record(k, "Ворота", stamp));
    disk::save(&dir, id, &b.encode()).unwrap();
    let show = |worker: &mut Service| render(&doc, worker, 8, false).tagged(0).unwrap();
    {
        let _session = attach(&dir);
        for _ in 0..100 {
            assert_eq!(show(&mut llm), "Ворота");
        }
        assert!(requests.try_recv().is_err());
    }
    let bytes = disk::load(&dir, id).unwrap();
    assert_eq!(
        book::Book::restore(&bytes, now()).unwrap().entries().next(),
        Some((k, "Puerta", "Ворота"))
    );
    assert_eq!(
        book::Book::restore(&bytes, stamp + 7 * 86400)
            .unwrap()
            .len(),
        0
    );
    {
        let _session = attach(&dir);
        assert_eq!(show(&mut llm), "Ворота");
        request_again("Puerta");
        assert!(matches!(render(&doc, &mut llm, 8, false), Output::Pending));
        assert!(llm.poll());
        let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        complete(&replies, &batch, &["Дверь"]);
        assert!(llm.poll());
        assert_eq!(show(&mut llm), "Дверь");
        assert!(browser::tests::displayed("Дверь"));
    }
    let _session = attach(&dir);
    let (mut reopened, requests, _) = ready_llm(8);
    assert_eq!(show(&mut reopened), "Дверь");
    assert!(requests.try_recv().is_err());
}

#[test]
fn assistance_is_opt_in_budgeted_and_persistent() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let s = attach(&dir);
    assert!(!assisted());
    earn(9000);
    assert!(!reserve());
    act(5);
    assert!(assisted());
    earn(3839);
    assert!(!reserve());
    earn(1);
    assert!(reserve());
    assert!(!reserve());
    let example = ["Sample input".to_string(), "Sample answer".to_string()];
    save_sample([17; 32], &example);
    drop(s);
    let _reopened = attach(&dir);
    assert!(assisted());
    assert!(!reserve());
    assert_eq!(sample([17; 32]), Some(example));
    act(3);
    assert!(assisted());
    assert_eq!(sample([17; 32]), None);
    act(6);
    assert!(!assisted());
}

#[test]
fn compatible_whole_labels_share_but_fragments_keep_their_context() {
    let plain = scope::Scope::new(8, None, &document("Puerta")).unwrap();
    assert_eq!(
        plain.key(&[1; 32], true, "Puerta"),
        plain.key(&[1; 32], false, "Puerta")
    );
    let chat = scope::Scope::new(1, None, &document("Puerta")).unwrap();
    assert_ne!(
        chat.key(&[1; 32], true, "Puerta"),
        chat.key(&[1; 32], false, "Puerta")
    );
}

#[test]
fn one_assisted_miss_then_local_reuse_without_extra_requests() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let _session = attach(&dir);
    act(5);
    let (mut llm, requests, replies) = ready_llm(8);
    for n in 1..=5 {
        let doc = document(&format!("Puerta #{n}"));
        let output = render(&doc, &mut llm, 8, false);
        if n == 5 {
            assert_eq!(output.tagged(0).unwrap(), "Дверь #5");
            assert!(requests.try_recv().is_err());
            break;
        }
        assert!(matches!(output, Output::Pending));
        assert!(llm.poll());
        let job: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
        assert_eq!(job.example.is_some(), n == 2);
        let text = format!("0:Дверь #\x1f1:{n}");
        if n == 2 {
            let early = ReadyRow {
                id: job.id,
                index: 0,
                text: text.clone(),
            };
            replies
                .send(format!("ROW {}", serde_json::to_string(&early).unwrap()))
                .unwrap();
            assert!(llm.poll());
            assert_eq!(
                render(&doc, &mut llm, 8, false).tagged(0).unwrap(),
                "Дверь #2"
            );
        }
        replies
            .send(
                serde_json::to_string(&BatchResult {
                    id: job.id,
                    fields: None,
                    commands: vec![],
                    replies: vec![Reply {
                        status: 2,
                        tokens: 4000,
                        text,
                        advice: (n == 2).then(|| "independent".into()),
                        ..Default::default()
                    }],
                })
                .unwrap(),
            )
            .unwrap();
        assert!(llm.poll());
        assert_eq!(
            render(&doc, &mut llm, 8, false).tagged(0).unwrap(),
            format!("Дверь #{n}")
        );
    }
}

#[test]
fn late_completion_cannot_overwrite_a_replacement() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let session = attach(&dir);
    let frame = frame(8, &document("Puerta"), None, false);
    let get = || ticket(&[1; 32], true, None, "Puerta").unwrap();
    let old = get();
    old.record("Puerta", "Старое", false);
    old.reject();
    let fresh = get();
    fresh.record("Puerta", "Новое", false);
    old.record("Puerta", "Старое", false);
    assert!(!old.matches(&fresh));
    assert!(matches!(fresh.lookup(),Lookup::Hit(v) if v=="Новое"));
    drop(session);
    let _next = attach(&dir);
    assert!(matches!(get().lookup(),Lookup::Hit(v) if v=="Новое"));
    drop(frame);
}

#[test]
fn cef_labels_survive_reopen_and_only_retry_with_the_browser_enabled() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let doc = document("Puerta");
    let epoch = crate::surfaces::cef_epoch();
    {
        let _session = attach(&dir);
        let (mut cpu, requests, replies) = ready_service(false);
        assert!(matches!(render(&doc, &mut cpu, 32, false), Output::Pending));
        assert_eq!(requests.try_recv().unwrap().0, "Puerta");
        replies.send("Вход".into()).unwrap();
        assert!(cpu.poll());
        assert_eq!(render(&doc, &mut cpu, 32, false).tagged(0).unwrap(), "Вход");
        cpu.reset_decoder();
        assert_eq!(render(&doc, &mut cpu, 32, false).tagged(0).unwrap(), "Вход");
        assert!(requests.try_recv().is_err());
    }
    let _session = attach(&dir);
    let (mut llm, requests, replies) = ready_llm(32);
    assert_eq!(render(&doc, &mut llm, 32, false).tagged(0).unwrap(), "Вход");
    assert_eq!(llm.admitted, 0);
    request_again("Puerta");
    // The browser route ID overlaps an unrelated client setting.
    retry_recent(&mut llm, 32);
    assert!(llm.poll() && requests.try_recv().is_err());
    retry_recent(&mut llm, crate::compat::CEF_OFF);
    assert!(llm.poll());
    let batch: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    assert_eq!(batch.surface, 32);
    assert_eq!(batch.items, ["Puerta"]);
    assert_eq!(crate::surfaces::cef_epoch(), epoch);
    complete(&replies, &batch, &["Дверь"]);
    assert!(llm.poll());
    assert_ne!(crate::surfaces::cef_epoch(), epoch);
    assert_eq!(render(&doc, &mut llm, 32, false).tagged(0).unwrap(), "Дверь");
    assert!(browser::tests::displayed("Дверь"));
    assert!(requests.try_recv().is_err());
}

#[test]
fn recent_retry_uses_the_original_query_after_the_window_closes() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let _session = attach(&dir);
    let (mut llm, requests, replies) = ready_llm(8);
    let doc = document("Puerta");
    assert!(matches!(render(&doc, &mut llm, 8, false), Output::Pending));
    assert!(llm.poll());
    let first: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    complete(&replies, &first, &["Gate"]);
    assert!(llm.poll());
    assert_eq!(render(&doc, &mut llm, 8, false).tagged(0).unwrap(), "Gate");
    request_again("Puerta");
    retry_recent(&mut llm, 0);
    let route = llm.memory_route;
    llm.memory_route = [55; 32];
    retry_recent(&mut llm, 8);
    assert!(llm.poll() && requests.try_recv().is_err());
    llm.memory_route = route;
    retry_recent(&mut llm, 8);
    assert!(llm.poll());
    let next: Batch = serde_json::from_str(&requests.try_recv().unwrap().0).unwrap();
    assert_eq!(next.items, ["Puerta"]);
    complete(&replies, &next, &["Door"]);
    assert!(llm.poll());
    assert!(browser::tests::displayed("Door"));
    retry_recent(&mut llm, 8);
    assert!(llm.poll() && requests.try_recv().is_err());
}

#[test]
fn recent_retry_bypasses_only_the_requested_completed_chat_line() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let _session = attach(&dir);
    let (mut worker, requests, replies) = ready_service(false);
    let draw = |s: &mut Service, slot, text: &str| {
        let row = crate::client::Row {
            slot, stamp: 1, body: text.as_bytes().to_vec(), prefix: vec![], color: 1, prefix_color: 0,
        };
        crate::view::decoded(&row, &document(text), Some(s)).0[0].1.clone()
    };
    worker.cache.insert("Puerta".into(), "Gate".into());
    worker.cache.insert("Casa".into(), "House".into());
    assert_eq!(draw(&mut worker, 1, "Puerta"), "Gate");
    assert_eq!(draw(&mut worker, 2, "Casa"), "House");
    worker.cache.clear();
    request_again("Puerta");
    assert_eq!(draw(&mut worker, 2, "Casa"), "House");
    draw(&mut worker, 1, "Puerta");
    assert_eq!(requests.try_recv().unwrap().0, "Puerta");
    replies.send("Door".into()).unwrap();
    assert!(worker.poll());
    assert_eq!(draw(&mut worker, 1, "Puerta"), "Door");
    assert!(browser::tests::displayed("Door"));
    assert!(requests.try_recv().is_err());
}

#[test]
fn recent_chat_retry_accepts_a_changed_history_without_reusing_the_old_answer() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let [dir, _] = disk::test_dirs();
    let _session = attach(&dir);
    let (mut llm, requests, replies) = ready_llm(1);
    let doc = document("Puerta");
    {
        let _frame = frame(1, &doc, None, false);
        let mut earlier = ticket(&llm.memory_route, true, None, "Puerta").unwrap();
        earlier.history = Some([9; 32]);
        earlier.key = scope::bind(earlier.base, earlier.history.unwrap());
        earlier.offer("Puerta", "Gate", earlier);
    }
    request_again("Puerta");
    assert!(matches!(render(&doc, &mut llm, 1, false), Output::Pending));
    assert!(with(|s| s.repeat.is_none()).unwrap());
    wait_until(|| {
        assert!(llm.poll());
        let Ok((message, _, _)) = requests.try_recv() else { return false };
        let batch: Batch = serde_json::from_str(&message).unwrap();
        assert_eq!(batch.items, ["Puerta"]);
        complete(&replies, &batch, &["Door"]);
        true
    });
    assert!(llm.poll());
    assert_eq!(render(&doc, &mut llm, 1, false).tagged(0).unwrap(), "Door");
    assert!(browser::tests::displayed("Door"));
}
