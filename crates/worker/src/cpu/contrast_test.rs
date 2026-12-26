//! Offline fixed-target diagnostic. Never sample or translate a sentence.
use super::{ChatModel, NetworkFetch, Transfer, load, test_models};
use std::{ops::Range, time::Instant};

// Match the word and punctuation units from score_attention.py on this subset.
fn lexical(s: &str) -> Vec<Range<usize>> {
    let mut ranges: Vec<Range<usize>> = vec![];
    let mut continuing = false;
    for (start, c) in s.char_indices() {
        let word = c.is_alphanumeric() || c == '_';
        let end = start + c.len_utf8();
        if word && continuing {
            ranges.last_mut().unwrap().end = end;
        } else if !c.is_whitespace() {
            ranges.push(start..end);
        }
        continuing = word;
    }
    ranges
}

fn tokenize(model: &ChatModel, text: &str) -> (Vec<u32>, Vec<Vec<usize>>) {
    let ids = model.output.encode(text);
    let (decoded, spans) = model.output.decode_with_offsets(&ids);
    assert_eq!(
        decoded, text,
        "This diagnostic requires reversible tokenization"
    );
    let items = lexical(text)
        .iter()
        .map(|word| {
            let indices: Vec<_> = spans
                .iter()
                .enumerate()
                .filter(|(_, s)| s.start < word.end && word.start < s.end)
                .map(|(i, _)| i)
                .collect();
            assert!(!indices.is_empty());
            indices
        })
        .collect();
    (ids, items)
}

fn log_probabilities(model: &ChatModel, memory: &[f32], target: &[u32]) -> Vec<f32> {
    let mut cells = vec![vec![0.; model.width]; model.depth + 1];
    let mut previous = model.output.eos_id();
    target
        .iter()
        .enumerate()
        .map(|(pos, &id)| {
            let state = model.engine.decode_step(
                previous,
                pos,
                memory,
                memory.len() / model.width,
                &mut cells,
            );
            let scores = model.engine.project(&state);
            let peak = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let log_sum = scores.iter().map(|x| (x - peak).exp()).sum::<f32>().ln();
            previous = id;
            let value = (scores[id as usize] - peak) - log_sum;
            assert!(value.is_finite());
            value
        })
        .collect()
}

fn align(model: &ChatModel, source: &str, target: &str) -> Vec<Vec<f32>> {
    let (mut ids, units) = tokenize(model, source);
    ids.push(model.output.eos_id());
    assert_eq!(ids, model.engine.src_ids(source));
    let memory = model.engine.encode(&ids);
    let (destination, words) = tokenize(model, target);
    let full = log_probabilities(model, &memory, &destination);
    units
        .iter()
        .map(|pieces| {
            // Keep all other contextualized rows, including EOS, in the same order.
            let mut subset = Vec::with_capacity(memory.len());
            for (i, row) in memory.chunks_exact(model.width).enumerate() {
                if !pieces.contains(&i) {
                    subset.extend_from_slice(row);
                }
            }
            let reduced = log_probabilities(model, &subset, &destination);
            words
                .iter()
                .map(|tokens| {
                    tokens.iter().map(|&i| full[i] - reduced[i]).sum::<f32>() / tokens.len() as f32
                })
                .collect()
        })
        .collect()
}

// The fixture is UTF-8 JSONL. Only these unescaped string fields enter the model.
// The Python evaluator cross-checks both texts and the matrix dimensions.
fn field<'a>(line: &'a str, prefix: &str) -> &'a str {
    let text = line
        .split_once(prefix)
        .unwrap()
        .1
        .split_once('"')
        .unwrap()
        .0;
    assert!(!text.contains('\\'));
    text
}

#[test]
#[ignore = "fixed-target CPU contrast with installed Firefox packages"]
fn fixed_pair() {
    let root = test_models();
    let mut fetch = Transfer {
        net: NetworkFetch::new(),
        done: 0,
        total: 0,
    };
    let fixture = include_str!("../../../../bench/frozen-holdout.jsonl");
    for route in ["ru-en", "en-ru"] {
        let model = load(&root, route, &mut fetch, true).unwrap();
        let mut count = 0;
        for (id, line) in fixture.lines().enumerate() {
            if field(line, "\"route\": \"") != route {
                continue;
            }
            let source = field(line, "\"source\": \"");
            let target = field(line, "\"firefox\": [\"");
            if count == 0 {
                let _ = align(&model, source, target);
            }
            let mut times = vec![];
            let mut first = None;
            for _ in 0..3 {
                let start = Instant::now();
                let matrix = align(&model, source, target);
                times.push(start.elapsed().as_micros());
                if let Some(previous) = &first {
                    assert_eq!(previous, &matrix);
                } else {
                    first = Some(matrix);
                }
            }
            println!(
                "CONTRAST\t{id}\t{source}\t{target}\t{times:?}\t{:?}",
                first.unwrap()
            );
            count += 1;
        }
        assert_eq!(count, 8);
    }
}

// Score only the fixed next token. All variants share the same prefix state.
// The output bias cancels in a difference of logits for the same token.
#[test]
#[ignore = "requires installed offline Firefox packages"]
fn fixed_target_delta() {
    let root = test_models();
    let mut fetch = Transfer {
        net: NetworkFetch::new(),
        done: 0,
        total: 0,
    };
    for route in ["ru-en", "en-ru"] {
        let model = load(&root, route, &mut fetch, true).unwrap();
        let file = include_str!("../../models.txt")
            .lines()
            .find(|l| l.starts_with(&format!("{route} model.")))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap();
        let weights = super::Weights::load_mmapped(root.join(route).join(file)).unwrap();
        for (suite, engine, fixture) in [
            (
                "holdout",
                "firefox",
                include_str!("../../../../bench/frozen-holdout.jsonl"),
            ),
            (
                "holdout",
                "madlad",
                include_str!("../../../../bench/frozen-madlad.jsonl"),
            ),
            (
                "direct",
                "firefox",
                include_str!("../../../../bench/frozen-direct.jsonl"),
            ),
            (
                "direct",
                "madlad",
                include_str!("../../../../bench/frozen-direct.jsonl"),
            ),
        ] {
            let mut count = 0;
            for (i, line) in fixture.lines().enumerate() {
                let direction = field(line, "\"route\": \"");
                if !matches!(direction, "ru-en" | "en-ru") {
                    continue;
                }
                let src = field(line, "\"source\": \"");
                let dst = field(line, &format!("\"{engine}\": [\""));
                let (a, b) = if route == direction {
                    (src, dst)
                } else {
                    (dst, src)
                };
                let begin = Instant::now();
                let matrix = super::fixed::delta(&model, &weights, a, b).unwrap();
                let elapsed = begin.elapsed().as_micros();
                println!("DELTA\t{suite}\t{engine}\t{i}\t{route}\t{a}\t{b}\t{elapsed}\t{matrix:?}");
                count += 1;
            }
            assert_eq!(count, if suite == "direct" { 20 } else { 16 });
        }
    }
}
