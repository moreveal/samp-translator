#[cfg(test)]
mod context_test;
#[cfg(test)]
mod contrast_test;
pub(crate) mod fixed;

use crate::storage;
use fxtranslate::{cache::Cache, engine::Engine, fetch::NetworkFetch, remote::Record};
use sha2::{Digest, Sha256};
use std::io;
use std::path::Path;

fn verified(dir: &Path, pair: &str) -> bool {
    let mut count = 0;
    for line in include_str!("../models.txt").lines() {
        let mut fields = line.split_whitespace();
        if fields.next() != Some(pair) {
            continue;
        }
        let Ok(mut f) = std::fs::File::open(dir.join(fields.next().unwrap())) else {
            return false;
        };
        let mut hash = Sha256::new();
        if io::copy(&mut f, &mut hash).is_err()
            || format!("{:x}", hash.finalize()) != fields.next().unwrap()
        {
            return false;
        }
        count += 1;
    }
    matches!(count, 2 | 3)
}

use fxtranslate::fetch::{DownloadOutcome, Fetch, FetchError, Sink};
use fxtranslate::{spm::SpmVocab, weights::Weights};
struct Transfer {
    net: NetworkFetch,
    done: u64,
    total: u64,
}
impl Transfer {
    fn report(&self, n: u64) {
        if let Some(percent) = ((self.done + n) * 100).checked_div(self.total) {
            println!("PROGRESS {}", percent.min(99));
        }
    }
}
impl Fetch for Transfer {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.net.get(url)
    }
    fn get_to(
        &self,
        url: &str,
        offset: u64,
        sink: &mut dyn Sink,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<DownloadOutcome, FetchError> {
        let mut last = 0;
        self.net.get_to(url, offset, sink, &mut |n, total| {
            progress(n, total);
            if n.saturating_sub(last) >= 131072 || Some(n) == total {
                self.report(n);
                last = n;
            }
        })
    }
}
fn package_lock(dir: &Path) -> Result<std::fs::File, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true)
        .open(dir.join(".install.lock")).map_err(|e| e.to_string())?;
    file.lock().map_err(|e| e.to_string())?;
    Ok(file)
}

fn load(root: &Path, pair: &str, fetch: &mut Transfer, offline: bool) -> Result<ChatModel, String> {
    let dir = root.join(pair);
    let missing = !verified(&dir, pair);
    if missing && offline {
        return Err("unavailable offline".into());
    }
    let guard = if missing { Some(package_lock(&dir)?) } else { None };
    if missing && !verified(&dir, pair) {
        let (src, dst) = pair.split_once('-').unwrap();
        let cache = Cache::with_root(root);
        fetch.report(0);
        for row in include_str!("../models.txt").lines() {
            let fields: Vec<_> = row.split_whitespace().collect();
            if fields[0] != pair {
                continue;
            }
            cache.ensure(
                fetch,
                &Record {
                    name: fields[1].into(),
                    src: src.into(),
                    trg: dst.into(),
                    file_type: fields[1].split('.').next().unwrap().into(),
                    version: fields[3].into(),
                    architecture: None,
                    decompressed_hash: Some(fields[2].into()),
                    location: fields[4].into(),
                },
            )?;
            fetch.done += fields[6].parse::<u64>().map_err(|_| "model size")?;
        }
        if !verified(&dir, pair) {
            return Err("unexpected model revision".into());
        }
    }
    drop(guard);
    let names: Vec<_> = include_str!("../models.txt")
        .lines()
        .filter_map(|line| {
            let mut f = line.split_whitespace();
            (f.next() == Some(pair)).then(|| dir.join(f.next().unwrap()))
        })
        .collect();
    let weights = Weights::load_mmapped(&names[0])?;
    let config = weights.config();
    let vocab = |i: usize| SpmVocab::load(&names[i]).map_err(|e| e.to_string());
    let target = names.len() - 1;
    let output = vocab(target)?;
    let dash_tokens = (0..output.len() as u32)
        .filter(|&i| {
            output
                .piece(i)
                .trim_start_matches('▁')
                .starts_with(['-', '–', '—', '−'])
        })
        .collect();
    Ok(ChatModel {
        scorer: Weights::load_mmapped(&names[0]).ok(),
        engine: Engine::new(weights, vocab(1)?, vocab(target)?),
        source: (target != 1).then(|| vocab(1)).transpose()?,
        output,
        dash_tokens,
        depth: config.dec_depth,
        width: config.dim_emb,
    })
}

struct ChatModel {
    scorer: Option<Weights>,
    engine: Engine,
    source: Option<SpmVocab>,
    output: SpmVocab,
    dash_tokens: Vec<u32>,
    depth: usize,
    width: usize,
}
// BYTE pieces must be assembled before UTF-8 validation, including across tokens.
fn append_piece(bytes: &mut Vec<u8>, piece: &str) {
    if piece.len() == 6
        && piece.starts_with("<0x")
        && piece.ends_with('>')
        && let Ok(b) = u8::from_str_radix(&piece[3..5], 16)
    {
        bytes.push(b);
    } else if !matches!(piece, "<unk>" | "<s>" | "</s>" | "<pad>") {
        for c in piece.chars() {
            if c == '▁' {
                if !bytes.is_empty() {
                    bytes.push(b' ');
                }
            } else {
                bytes.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
            }
        }
    }
}
#[test]
fn byte_fallback() {
    let mut bytes = Vec::new();
    for piece in ["▁", "<0x51>", "uests", "▁", "<0xED>", "<0x95>", "<0x9C>"] {
        append_piece(&mut bytes, piece);
    }
    assert_eq!(String::from_utf8(bytes).unwrap(), "Quests 한");
}
fn aligned_bytes(text: String, styles: Vec<usize>, spans: &[(usize, usize)]) -> Option<(String, Vec<usize>)> {
    if spans.is_empty() {
        return Some((text, styles));
    }
    let units: Vec<_> = text.encode_utf16().collect();
    let mut result = Vec::new();
    let mut colors = Vec::new();
    let mut cursor = 0;
    for &(begin, end) in spans {
        result.extend_from_slice(units.get(cursor..begin)?);
        colors.extend_from_slice(styles.get(cursor..begin)?);
        let mut bytes = Vec::new();
        let mut at = begin;
        loop {
            let piece = String::from_utf16(units.get(at..at + 6)?).ok()?;
            append_piece(&mut bytes, &piece);
            at += 6;
            if at >= end { break; }
        }
        let decoded = std::str::from_utf8(&bytes).ok()?;
        for c in decoded.encode_utf16() {
            result.push(c);
            colors.push(*styles.get(begin)?);
        }
        cursor = end;
    }
    result.extend_from_slice(units.get(cursor..)?);
    colors.extend_from_slice(styles.get(cursor..)?);
    Some((String::from_utf16(&result).ok()?, colors))
}

#[test]
fn aligned_byte_token() {
    let (text, colors) = aligned_bytes("A<0x5F>B".into(), vec![0,1,1,1,1,1,1,2], &[(1,7)]).unwrap();
    assert_eq!(text, "A_B");
    assert_eq!(colors, [0,1,2]);
}

impl ChatModel {
    // Constrain the next token, before it enters the recurrent state. Never
    // slice the translation or repair its punctuation after detokenization.
    fn decode(&self, text: &str, beam: usize, mut preview: Option<&mut dyn FnMut(&str)>) -> String {
        let ids = self.engine.src_ids(text);
        let context = self.engine.encode(&ids);
        #[derive(Clone)]
        struct PathState {
            cells: Vec<Vec<f32>>,
            bytes: Vec<u8>,
            last: u32,
            score: f32,
            length: usize,
        }
        impl PathState {
            fn rank(&self) -> f32 {
                self.score / (5. + self.length as f32).powf(0.8)
            }
        }
        let eos = self.output.eos_id();
        let mut paths = vec![PathState {
            cells: vec![vec![0.; self.width]; self.depth + 1],
            bytes: vec![],
            last: eos,
            score: 0.,
            length: 0,
        }];
        let block_dash = !text.trim_start().starts_with(['-', '–', '—', '−']);
        for step in 0..(2 * ids.len() + 4).min(256) {
            let mut candidates = Vec::new();
            for mut path in paths {
                if step > 0 && path.last == eos {
                    candidates.push(path);
                    continue;
                }
                let h =
                    self.engine
                        .decode_step(path.last, step, &context, ids.len(), &mut path.cells);
                let mut scores = self.engine.project(&h);
                if block_dash && path.bytes.is_empty() {
                    for &id in &self.dash_tokens {
                        scores[id as usize] = f32::NEG_INFINITY;
                    }
                }
                let mut top = [0; 3];
                let mut count = 0;
                for (i, &score) in scores.iter().enumerate() {
                    if count == beam && score <= scores[top[count - 1]] {
                        continue;
                    }
                    let mut j = count.min(beam - 1);
                    while j > 0 && score > scores[top[j - 1]] {
                        top[j] = top[j - 1];
                        j -= 1;
                    }
                    top[j] = i;
                    count = (count + 1).min(beam);
                }
                if beam == 1 {
                    path.last = top[0] as u32;
                    if path.last != eos {
                        append_piece(&mut path.bytes, self.output.piece(path.last));
                    }
                    candidates.push(path);
                } else {
                    let max = scores[top[0]];
                    let norm = max + scores.iter().map(|x| (x - max).exp()).sum::<f32>().ln();
                    for &id in &top[..count] {
                        let mut next = path.clone();
                        next.score += scores[id] - norm;
                        next.last = id as u32;
                        next.length += 1;
                        if next.last != eos {
                            append_piece(&mut next.bytes, self.output.piece(next.last));
                        }
                        candidates.push(next);
                    }
                }
            }
            candidates.sort_by(|a, b| b.rank().total_cmp(&a.rank()));
            candidates.truncate(beam);
            paths = candidates;
            crate::progress::step();
            if paths.iter().all(|p| p.last == eos) {
                break;
            }
            if let Some(emit) = preview.as_mut()
                && let Some(n) = paths[0].bytes.iter().rposition(|b| *b == b' ')
                && let Ok(snapshot) = std::str::from_utf8(&paths[0].bytes[..n])
            {
                emit(snapshot);
            }
        }
        let best = paths.remove(0);
        if best.last != eos {
            return String::new();
        }
        String::from_utf8(best.bytes).unwrap_or_default()
    }
}

// The transport owns stdin/stdout. Backends own their models and route execution.
pub(crate) trait Backend {
    fn aligned(&self, source: &str) -> Option<String>;
    // A snapshot replaces the entire previous draft. A backend may revise any
    // word, or emit nothing until it can return the authoritative translation.
    fn translate(&self, text: &str, preview: Option<&mut dyn FnMut(&str)>) -> String;
}
struct FirefoxCpu {
    beam: usize,
    engine: ChatModel,
    second: Option<ChatModel>,
}
impl Backend for FirefoxCpu {
    fn aligned(&self, source: &str) -> Option<String> {
        let mut style = Vec::new();
        let mut text = String::new();
        for (index, run) in source.split('\x1f').enumerate() {
            if index >= 32 || run.chars().any(char::is_control) {
                return None;
            }
            style.extend(run.encode_utf16().map(|_| index));
            text.push_str(run);
        }
        for model in std::iter::once(&self.engine).chain(self.second.iter()) {
            if self.beam != 1 {
                let target = model.decode(&text, self.beam, None);
                if target.is_empty() || target.chars().any(char::is_control) { return None; }
                style = fixed::transfer(model, &text, &target, &style)
                    .unwrap_or_else(|| vec![32; target.encode_utf16().count()]);
                text = target;
                continue;
            }
            let a = model.engine.translate_aligned(&text);
            crate::progress::step();
            let normalized = a.source_normalized.replace('▁', " ");
            if normalized.strip_prefix(' ') == Some(text.as_str()) {
                style.insert(0, *style.first()?);
            } else if normalized != text {
                return None;
            }
            if text.is_empty()
                || a.target_text.is_empty()
                || a.target_text.chars().any(char::is_control)
            {
                return None;
            }
            if a.target_text.starts_with(['-', '–', '—']) && !text.starts_with(['-', '–', '—'])
            {
                return None;
            }
            let mut mapped = vec![None; a.target_text.encode_utf16().count()];
            for (tok, row) in a.target_tokens.iter().zip(&a.alignments) {
                if tok.begin == tok.end {
                    continue;
                }
                let mut weights = [0f32; 32];
                for (src, w) in a.source_tokens.iter().zip(row) {
                    if src.begin < src.end {
                        weights[*style.get(src.end - 1)?] += *w;
                    }
                }
                let (i, score) = weights
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))?;
                if *score < 0.05 {
                    return None;
                }
                mapped.get_mut(tok.begin..tok.end)?.fill(Some(i));
            }
            let styles = mapped.into_iter().collect::<Option<Vec<_>>>()?;
            let units: Vec<_> = a.target_text.encode_utf16().collect();
            let mut spans: Vec<(usize, usize)> = Vec::new();
            for tok in &a.target_tokens {
                if tok.end == tok.begin + 6 {
                    let piece = String::from_utf16(units.get(tok.begin..tok.end)?).ok()?;
                    if piece.starts_with("<0x") && piece.ends_with('>') && piece.is_ascii()
                        && u8::from_str_radix(&piece[3..5], 16).is_ok() {
                        if let Some(last) = spans.last_mut().filter(|last| last.1 == tok.begin && styles[last.0] == styles[tok.begin]) {
                            last.1 = tok.end;
                        } else {
                            spans.push((tok.begin, tok.end));
                        }
                    }
                }
            }
            (text, style) = aligned_bytes(a.target_text, styles, &spans)?;
        }
        let mut parts = Vec::<String>::new();
        let mut last = None;
        let mut pos = 0;
        for c in text.chars() {
            let index = *style.get(pos)?;
            pos += c.len_utf16();
            if last != Some(index) {
                parts.push(format!("{index}:"));
                last = Some(index);
            }
            parts.last_mut()?.push(c);
        }
        Some(parts.join("\x1f"))
    }
    fn translate(&self, text: &str, preview: Option<&mut dyn FnMut(&str)>) -> String {
        if let Some(next) = &self.second {
            let intermediate = self.engine.decode(text, self.beam, None);
            if intermediate.is_empty() {
                return intermediate;
            }
            next.decode(&intermediate, self.beam, preview)
        } else {
            self.engine.decode(text, self.beam, preview)
        }
    }
}
#[cfg(test)]
fn test_models() -> std::path::PathBuf {
    std::env::var_os("SAMP_TEST_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target"))
        .join("models")
}

#[test]
#[ignore = "requires installed offline pt-en model"]
fn document_cpu_comparison() {
    use std::time::Instant;
    let rows = ["Ajuda geral", "Comandos importantes", "Informacoes de empregos",
        "Postos de gasolina", "Documentos", "Informacoes da conta", "Selecionar",
        "Onde posso comprar um carro?", "Voltar", "Sair", "Primeiro emprego", "Licencas"];
    let mut fetch = Transfer { net: NetworkFetch::new(), done: 0, total: 0 };
    let start = Instant::now();
    let model = load(&test_models(), "pt-en", &mut fetch, true).unwrap();
    println!("PT-EN load {:?}", start.elapsed());
    let serial = || rows.iter().map(|s| model.decode(s, 1, None)).collect::<Vec<_>>();
    let expected = serial();
    assert!(expected.iter().all(|s| !s.is_empty()));
    let lanes = std::thread::available_parallelism().unwrap().get().div_ceil(2);
    for mode in ["serial", "two_lanes", "parallel", "greedy_batch", "context", "whole"] {
        let lanes = if mode == "two_lanes" { 2.min(lanes) } else { lanes };
        let mut first = Vec::new();
        let mut times = Vec::new();
        for i in 0..=20 {
            let start = Instant::now();
            let out: Vec<String> = match mode {
                "serial" => rows.iter().enumerate().map(|(index, source)| {
                    let result = model.decode(source, 1, None);
                    if index == 0 && i > 0 { first.push(start.elapsed().as_micros()); }
                    result
                }).collect(),
                "two_lanes" | "parallel" => rows.chunks(lanes).flat_map(|group| {
                    std::thread::scope(|scope| {
                        let handles: Vec<_> = group.iter().map(|s|
                            scope.spawn(|| (model.decode(s, 1, None), start.elapsed().as_micros()))).collect();
                        let group: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
                        if i > 0 && first.len() < i {
                            first.push(group.iter().map(|r| r.1).min().unwrap());
                        }
                        group.into_iter().map(|r| r.0).collect::<Vec<_>>()
                    })
                }).collect(),
                "context" => {
                    let ids = rows.iter().map(|s| model.engine.src_ids(s)).collect::<Vec<_>>();
                    let batch = model.engine.encode_batch(&ids);
                    rows.iter().enumerate().map(|(index, source)| {
                        let neighbors: Vec<_> = (0..rows.len()).filter(|&j| j != index)
                            .map(|j| batch.sentence(j)).collect();
                        let (result, _) = context_test::decode_field(&model, source,
                            batch.sentence(index).to_vec(), &neighbors, 0.1);
                        if index == 0 && i > 0 { first.push(start.elapsed().as_micros()); }
                        if i == 0 && result != expected[index] {
                            println!("PT-EN context fixture field {index}: {:?} -> {:?}", expected[index], result);
                        }
                        result
                    }).collect()
                }
                "greedy_batch" => {
                    let ids = rows.iter().map(|s| model.engine.src_ids(s)).collect::<Vec<_>>();
                    model.engine.greedy_batch(&ids).iter().map(|tokens| {
                        let mut bytes = vec![];
                        for &t in tokens { append_piece(&mut bytes, model.output.piece(t)); }
                        String::from_utf8(bytes).unwrap_or_default()
                    }).collect()
                }
                _ => model.decode(&rows.join("\n"), 1, None).lines().map(str::to_owned).collect(),
            };
            if i > 0 { times.push(start.elapsed().as_micros()); }
            if matches!(mode, "parallel" | "two_lanes") { assert_eq!(out, expected); }
            if i == 0 { println!("{mode}: fields={} exact={}", out.len(), out == expected); }
        }
        times.sort_unstable();
        if !first.is_empty() {
            first.sort_unstable();
            println!("{mode} first median={}us p95={}us", first[9], first[18]);
        }
        println!("{mode} lanes={lanes} median={}us p95={}us", times[9], times[18]);
    }
}

#[test]
#[ignore = "requires installed offline Firefox packages"]
fn beam_links_preserve_final_translation() {
    let root = test_models();
    let beam = open_backend(&root, "en-ru", 3, true, None).unwrap();
    let greedy = open_backend(&root, "en-ru", 1, true, None).unwrap();
    let mut matched = 0;
    let mut diverged = 0;
    for marked in [
        "Do \x1fnot\x1f wait at the station.",
        "Turn \x1fit\x1f off.",
        "Where is the \x1fairport\x1f?",
        "I \x1fdisagree\x1f.",
    ] {
        let plain = marked.replace('\x1f', "");
        let colored = beam.aligned(marked).unwrap();
        let final_text = beam.translate(&plain, None);
        assert_eq!(colored.split('\x1f').map(|p|p.split_once(':').unwrap().1).collect::<String>(), final_text);
        assert!(!final_text.is_empty());
        if let Some(value) = greedy.aligned(marked) {
            let linked: String = value
                .split('\x1f')
                .map(|part| part.split_once(':').unwrap().1)
                .collect();
            if linked == final_text {
                matched += 1;
            } else {
                diverged += 1;
            }
        }
    }
    assert!(matched > 0 && diverged > 0);
}

pub(crate) fn open_backend(
    root: &Path,
    pair: &str,
    beam: usize,
    offline: bool,
    legacy: Option<&Path>,
) -> Result<impl Backend, String> {
    let (src, dst) = pair.split_once('-').ok_or("invalid route")?;
    let known = |lang: &str| {
        lang == "en"
            || include_str!("../models.txt")
                .lines()
                .any(|r| r.split_once('-').unwrap().0 == lang)
    };
    if src == dst || !known(src) || !known(dst) {
        return Err("unsupported route".into());
    }
    let legs = if src == "en" || dst == "en" {
        vec![pair.to_owned()]
    } else {
        vec![format!("{src}-en"), format!("en-{dst}")]
    };
    let total = legs
        .iter()
        .filter(|leg| {
            let dir = root.join(leg);
            if verified(&dir, leg) {
                return false;
            }
            let Some(from) = legacy.map(|old| old.join(leg)).filter(|dir| dir.is_dir()) else {
                return true;
            };
            let Ok(_guard) = package_lock(&dir) else {
                return true;
            };
            for row in include_str!("../models.txt").lines() {
                let fields: Vec<_> = row.split_whitespace().collect();
                if fields[0] == leg.as_str() {
                    let _ = storage::import(&from, &dir, fields[1], fields[5].parse().unwrap(), fields[2]);
                }
            }
            !verified(&dir, leg)
        })
        .map(|leg| {
            include_str!("../models.txt")
                .lines()
                .filter(|r| r.split_whitespace().next() == Some(leg.as_str()))
                .map(|r| r.split_whitespace().nth(6).unwrap().parse::<u64>().unwrap())
                .sum::<u64>()
        })
        .sum();
    let mut fetch = Transfer {
        net: NetworkFetch::new(),
        done: 0,
        total,
    };
    let engine = load(root, &legs[0], &mut fetch, offline)?;
    let second = legs
        .get(1)
        .map(|leg| load(root, leg, &mut fetch, offline))
        .transpose()?;
    Ok(FirefoxCpu {
        engine,
        second,
        beam,
    })
}
#[test]
#[ignore = "requires installed offline Firefox packages"]
fn beam_reordered_colors_follow_words() {
    let root = test_models();
    let backend = open_backend(&root, "ru-en", 3, true, None).unwrap();
    let value = backend.aligned("Синий\x1f фургон забрал \x1fмеханик\x1f.").unwrap();
    let mut translated = String::new();
    let mut fields = [const { String::new() }; 4];
    for run in value.split('\x1f') {
        let (index, text) = run.split_once(':').unwrap();
        translated.push_str(text);
        if index != "32" {
            fields[index.parse::<usize>().unwrap()].push_str(text);
        }
    }
    assert_eq!(translated, backend.translate("Синий фургон забрал механик.", None));
    assert_eq!(fields[0].to_lowercase(), "blue");
    assert_eq!(fields[2].to_lowercase(), "mechanic");
}
