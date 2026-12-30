use super::ChatModel;
use std::ops::Range;
pub(crate) fn lexical(s: &str) -> Vec<Range<usize>> {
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

fn tokenize(vocab: &super::SpmVocab, text: &str) -> Option<(Vec<u32>, Vec<Vec<usize>>)> {
    let ids = vocab.encode(text);
    let (decoded, spans) = vocab.decode_with_offsets(&ids);
    if decoded != text {
        return None;
    }
    let items = lexical(text)
        .iter()
        .map(|word| {
            let indices: Vec<_> = spans
                .iter()
                .enumerate()
                .filter(|(_, s)| s.start < word.end && word.start < s.end)
                .map(|(i, _)| i)
                .collect();

            indices
        })
        .collect();
    Some((ids, items))
}

pub(super) fn delta(
    model: &ChatModel,
    weights: &super::Weights,
    src: &str,
    dst: &str,
) -> Option<Vec<Vec<f32>>> {
    let source = model.source.as_ref().unwrap_or(&model.output);
    let (mut ids, units) = tokenize(source, src)?;
    ids.push(source.eos_id());
    if ids != model.engine.src_ids(src) || units.iter().any(Vec::is_empty) {
        return None;
    }
    let memory = model.engine.encode(&ids);
    let (tokens, words) = tokenize(&model.output, dst)?;
    let mut scores = vec![vec![0.; tokens.len()]; units.len()];
    let mut cells = vec![vec![0.; model.width]; model.depth + 1];
    let mut previous = model.output.eos_id();
    let mut embedding = vec![0.; model.width];
    let mut reduced = Vec::with_capacity(memory.len());
    for (pos, &id) in tokens.iter().enumerate() {
        crate::progress::step();
        let prefix = cells.clone();
        let full = model
            .engine
            .decode_step(previous, pos, &memory, ids.len(), &mut cells);
        weights.trg_embed_row_into(id, &mut embedding);
        for (i, pieces) in units.iter().enumerate() {
            reduced.clear();
            for (j, row) in memory.chunks_exact(model.width).enumerate() {
                if !pieces.contains(&j) {
                    reduced.extend_from_slice(row);
                }
            }
            let hidden = model.engine.decode_step(
                previous,
                pos,
                &reduced,
                reduced.len() / model.width,
                &mut prefix.clone(),
            );
            scores[i][pos] = full
                .iter()
                .zip(hidden)
                .zip(&embedding)
                .map(|((&x, y), &w)| (x - y) * w)
                .sum();
        }
        previous = id;
    }
    Some(
        scores
            .iter()
            .map(|row| {
                words
                    .iter()
                    .map(|ids| ids.iter().map(|&j| row[j]).sum::<f32>() / ids.len() as f32)
                    .collect()
            })
            .collect(),
    )
}

fn best(values: impl Iterator<Item = f32>) -> Option<usize> {
    let mut peak = 0.;
    let mut winner = None;
    for (i, value) in values.enumerate() {
        if !value.is_finite() {
            return None;
        }
        if value > peak {
            peak = value;
            winner = Some(i);
        } else if value == peak {
            winner = None;
        }
    }
    winner
}

pub(super) fn transfer(
    model: &ChatModel,
    src: &str,
    dst: &str,
    styles: &[usize],
) -> Option<Vec<usize>> {
    let source = lexical(src);
    let target = lexical(dst);
    if source.is_empty()
        || target.is_empty()
        || source.len() > 12
        || target.len() > 20
        || src.chars().count() > 80
        || dst.chars().count() > 100
    {
        return None;
    }
    let matrix = delta(model, model.scorer.as_ref()?, src, dst)?;
    let mut output = vec![32; dst.len()];
    for (j, range) in target.iter().enumerate() {
        let Some(i) = best(matrix.iter().map(|row| row[j])) else {
            continue;
        };
        if best(matrix[i].iter().copied()) != Some(j) {
            continue;
        }
        let field = &source[i];
        let offset = src[..field.start].encode_utf16().count();
        let colors = styles.get(offset..offset + src[field.clone()].encode_utf16().count())?;
        if colors.iter().all(|c| *c == colors[0]) {
            output[range.clone()].fill(colors[0]);
        }
    }
    Some(
        dst.char_indices()
            .flat_map(|(i, c)| std::iter::repeat_n(output[i], c.len_utf16()))
            .collect(),
    )
}
