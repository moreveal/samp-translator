//! Offline experiment only. No RPC, global history or changes to release decoding.
use super::{ChatModel, NetworkFetch, Transfer, append_piece, load};
use std::{path::Path, time::Instant};

// Two independent scopes per group, each with a separate prior and current ID.
// Only the current source is identical. The prior belongs to that scope alone.
type Group = (&'static str, [&'static str; 2]);
const RU: &[Group] = &[
    (
        "Проверьте перевод.",
        ["Банк отправил перевод.", "Перевод текста готов."],
    ),
    (
        "Счёт изменился.",
        [
            "На стадионе объявили счёт матча.",
            "Проверьте счёт в банке.",
        ],
    ),
    (
        "Где ключ?",
        ["Мне нужен ключ от машины.", "В лесу есть родник."],
    ),
    (
        "Нужна карта.",
        ["Банк выпустил новую карту.", "Я заблудился на дороге."],
    ),
    (
        "Откройте замок.",
        [
            "Ключ подходит к замку.",
            "Туристы хотят войти в старый замок.",
        ],
    ),
    (
        "Я не вижу лук.",
        ["Лук лежит рядом с морковью.", "Я принёс стрелы и лук."],
    ),
    (
        "Коса сломалась.",
        ["Нужна коса для травы.", "У куклы длинная коса."],
    ),
    (
        "Я не нашёл ручку.",
        ["Мне нечем писать.", "Нужна ручка от двери."],
    ),
];
const EN: &[Group] = &[
    ("I sold it.", ["I bought a boat.", "I bought a truck."]),
    (
        "I didn't open it.",
        ["I found a suitcase.", "I found a box."],
    ),
    (
        "I can't see it.",
        ["I parked my car here.", "I parked my van here."],
    ),
    ("I lost it.", ["I had the key.", "I had the card."]),
];
const WEIGHTS: [f32; 3] = [0.0, 0.1, 0.2];

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot = |u: &[f32], v: &[f32]| u.iter().zip(v).map(|(x, y)| x * y).sum::<f32>();
    dot(a, b) / (dot(a, a) * dot(b, b)).sqrt().max(f32::EPSILON)
}

fn reply(model: &ChatModel, text: &str, prior: &[f32], weight: f32) -> (String, usize) {
    let ids = model.engine.src_ids(text);
    let source = model.engine.encode(&ids);
    decode_field(model, text, source, &[prior], weight)
}

pub(super) fn decode_field(
    model: &ChatModel,
    text: &str,
    mut source: Vec<f32>,
    neighbors: &[&[f32]],
    weight: f32,
) -> (String, usize) {
    let length = source.len() / model.width;
    let mut changed = 0;
    if weight > 0.0 {
        let width = model.width;
        // Exclude each EOS. Keep all original positions and the current length.
        for token in source.chunks_exact_mut(width).take(length - 1) {
            let Some((score, nearest)) = neighbors
                .iter()
                .flat_map(|prior| prior[..prior.len() - width].chunks_exact(width))
                .map(|row| (cosine(token, row), row))
                .max_by(|a, b| a.0.total_cmp(&b.0))
            else {
                continue;
            };
            if score >= 0.30 {
                for (value, other) in token.iter_mut().zip(nearest) {
                    *value += weight * (other - *value);
                }
                changed += 1;
            }
        }
    }

    // Mirror the production greedy path with a fresh decoder for each ID.
    let mut cells = vec![vec![0.; model.width]; model.depth + 1];
    let eos = model.output.eos_id();
    let mut previous = eos;
    let mut bytes = vec![];
    let block_dash = !text.trim_start().starts_with(['-', '–', '—', '−']);
    for step in 0..(2 * length + 4).min(256) {
        let h = model
            .engine
            .decode_step(previous, step, &source, length, &mut cells);
        let mut scores = model.engine.project(&h);
        if block_dash && bytes.is_empty() {
            for &id in &model.dash_tokens {
                scores[id as usize] = f32::NEG_INFINITY;
            }
        }
        previous = (1..scores.len())
            .fold(0, |best, i| if scores[i] > scores[best] { i } else { best })
            as u32;
        if previous == eos {
            break;
        }
        append_piece(&mut bytes, model.output.piece(previous));
    }
    (String::from_utf8(bytes).unwrap(), changed)
}

#[test]
#[ignore = "offline context experiment with installed Firefox packages"]
fn separate_context() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/models");
    let mut fetch = Transfer {
        net: NetworkFetch::new(),
        done: 0,
        total: 0,
    };
    for (pair, groups) in [("ru-en", RU), ("en-ru", EN)] {
        let model = load(&root, pair, &mut fetch, true).unwrap();
        let mut times = [vec![], vec![], vec![]];
        let mut context_times = vec![];
        let mut affected = [0; 3];
        for (group, &(current, history)) in groups.iter().enumerate() {
            let reference = model.decode(current, 1, None);
            let memories = history.map(|prior| {
                let start = Instant::now();
                let encoded = model.engine.encode(&model.engine.src_ids(prior));
                context_times.push(start.elapsed().as_micros());
                encoded
            });
            let mut answers = [[None, None, None], [None, None, None]];
            for trial in 0..3 {
                for (scope, prior) in memories.iter().enumerate() {
                    for offset in 0..3 {
                        let index = (trial + offset) % 3;
                        let start = Instant::now();
                        let (output, changed) = reply(&model, current, prior, WEIGHTS[index]);
                        times[index].push(start.elapsed().as_micros());
                        if index == 0 {
                            assert_eq!(output, reference);
                        }
                        if trial == 0 {
                            affected[index] += changed;
                            answers[scope][index] = Some(output);
                        } else {
                            assert_eq!(answers[scope][index].as_ref(), Some(&output));
                        }
                    }
                }
            }
            for (scope, row) in answers.iter().enumerate() {
                println!(
                    "{pair} group={group} scope={scope} {:?}",
                    row.each_ref().map(|s| s.as_ref().unwrap())
                );
            }
        }
        let report = |mut samples: Vec<u128>, label: &str| {
            samples.sort_unstable();
            let n = samples.len();
            println!(
                "{pair} {label} n={n} median_us={} p95_us={}",
                (samples[n / 2 - 1] + samples[n / 2]) / 2,
                samples[(95 * n).div_ceil(100) - 1]
            );
        };
        report(context_times, "prior");
        for (i, samples) in times.into_iter().enumerate() {
            if i > 0 {
                assert!(affected[i] > 0);
            }
            report(
                samples,
                &format!("weight={} mixed_tokens={}", WEIGHTS[i], affected[i]),
            );
        }
    }
}

// IDs 1 and 2 are the buttons. The table keeps a separate ID per cell,
// including both rows with the same action. Layout is outside the model.
type Fields = &'static [(u16, &'static str)];
const WINDOWS: &[(&str, Fields)] = &[
    (
        "network",
        &[
            (10, "Подключение к серверу"),
            (11, "Подключение прервано."),
            (12, "Проверьте подключение."),
            (1, "Повторить подключение"),
            (2, "Отмена"),
        ],
    ),
    (
        "bank",
        &[
            (10, "Банковский счёт"),
            (11, "Выберите счёт."),
            (1, "Открыть"),
            (2, "Назад"),
            (20, "Счёт"),
            (21, "Остаток"),
            (22, "Действие"),
            (30, "Основной счёт"),
            (31, "Доступно"),
            (32, "Перевести"),
            (40, "Запасной счёт"),
            (41, "Заблокировано"),
            (42, "Перевести"),
        ],
    ),
    (
        "money",
        &[
            (10, "Перевод денег"),
            (11, "Проверьте перевод."),
            (1, "Подтвердить перевод"),
            (2, "Отменить перевод"),
        ],
    ),
    (
        "language",
        &[
            (10, "Перевод текста"),
            (11, "Проверьте перевод."),
            (1, "Сохранить перевод"),
            (2, "Отменить перевод"),
        ],
    ),
];

#[derive(Clone)]
struct WindowReply {
    window: usize,
    revision: usize,
    rows: Vec<(u16, String)>,
}

impl WindowReply {
    fn ordered(&self, window: usize, revision: usize) -> Option<Vec<&str>> {
        let fields = WINDOWS.get(window)?.1;
        if self.window != window || self.revision != revision || self.rows.len() != fields.len() {
            return None;
        }
        fields
            .iter()
            .map(|(id, _)| {
                self.rows
                    .iter()
                    .find(|(key, _)| key == id)
                    .map(|(_, text)| text.as_str())
                    .filter(|text| !text.trim().is_empty())
            })
            .collect()
    }
}

#[test]
#[ignore = "offline single-window experiment with the installed Firefox package"]
fn window_context() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/models");
    let mut fetch = Transfer {
        net: NetworkFetch::new(),
        done: 0,
        total: 0,
    };
    let model = load(&root, "ru-en", &mut fetch, true).unwrap();
    let modes = [None, Some(0.0), Some(0.1), Some(0.2)];
    let mut times = [vec![], vec![], vec![], vec![]];
    let mut affected = [0; 4];
    for (window, &(name, fields)) in WINDOWS.iter().enumerate() {
        let reference: Vec<_> = fields
            .iter()
            .map(|&(_, text)| model.decode(text, 1, None))
            .collect();
        let mut results = [vec![], vec![], vec![], vec![]];
        for revision in 0..5 {
            for offset in 0..modes.len() {
                let mode = (revision + offset) % modes.len();
                let start = Instant::now();
                let encoded = modes[mode].map(|_| {
                    let tokens: Vec<_> = fields
                        .iter()
                        .map(|&(_, text)| model.engine.src_ids(text))
                        .collect();
                    model.engine.encode_batch(&tokens)
                });
                let mut reply = WindowReply {
                    window,
                    revision,
                    rows: vec![],
                };
                let mut first = None;
                for (i, &(id, text)) in fields.iter().enumerate() {
                    let value = if let Some(batch) = &encoded {
                        let others: Vec<_> = fields
                            .iter()
                            .enumerate()
                            .filter(|(_, (key, _))| *key != id)
                            .map(|(j, _)| batch.sentence(j))
                            .collect();
                        let (output, changed) = decode_field(
                            &model,
                            text,
                            batch.sentence(i).to_vec(),
                            &others,
                            modes[mode].unwrap(),
                        );
                        if revision == 0 {
                            affected[mode] += changed;
                        }
                        output
                    } else {
                        model.decode(text, 1, None)
                    };
                    reply.rows.push((id, value));
                    first.get_or_insert_with(|| start.elapsed().as_micros());
                }
                // Force out-of-order delivery before restoring the original field order.
                reply.rows.reverse();
                let ordered = reply.ordered(window, revision).expect("complete window");
                times[mode].push((first.unwrap(), start.elapsed().as_micros()));
                assert!(
                    ordered
                        .iter()
                        .copied()
                        .eq(reply.rows.iter().rev().map(|(_, v)| v.as_str()))
                );
                if mode <= 1 {
                    assert_eq!(ordered, reference);
                }
                if revision == 0 {
                    results[mode] = ordered.iter().map(|s| s.to_string()).collect::<Vec<_>>();
                }
                assert_eq!(ordered, results[mode]);
                assert!(reply.ordered(window, revision + 1).is_none());
                assert!(
                    reply
                        .ordered((window + 1) % WINDOWS.len(), revision)
                        .is_none()
                );
                let mut broken = reply.clone();
                broken.rows[0].0 = broken.rows[1].0;
                assert!(broken.ordered(window, revision).is_none());
                reply.rows.pop();
                assert!(reply.ordered(window, revision).is_none());
            }
        }
        for (i, &(id, _)) in fields.iter().enumerate() {
            println!(
                "window={name} id={id} {:?}",
                results.each_ref().map(|rows| &rows[i])
            );
        }
    }
    for (mode, samples) in times.into_iter().enumerate() {
        if mode > 1 {
            assert!(affected[mode] > 0);
        }
        let (first, complete): (Vec<_>, Vec<_>) = samples.into_iter().unzip();
        let stats = |mut v: Vec<u128>| {
            v.sort_unstable();
            let n = v.len();
            ((v[n / 2 - 1] + v[n / 2]) / 2, v[(n * 95).div_ceil(100) - 1])
        };
        println!(
            "window mode={:?} n={} mixed_tokens={} first_us={:?} complete_us={:?}",
            modes[mode],
            first.len(),
            affected[mode],
            stats(first),
            stats(complete)
        );
    }
}
