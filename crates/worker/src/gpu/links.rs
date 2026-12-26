//! Score the selected MADLAD translation without changing its text. Each
//! variant omits one lexical item, never a color or a tokenizer placeholder.
use sentencepiece_rs::SentencePieceProcessor;
use std::ffi::{CString, c_char};
use std::ops::Range;

#[cfg(test)]
mod tests;

pub(super) type Score =
    unsafe extern "C" fn(*const *const c_char, usize, *const c_char, *mut f32, usize) -> bool;

const MAX_ITEMS: usize = 24;
const MAX_TOKENS: usize = 64;
// Incoming requests and drafts share a worker. Bound the total cost of the
// omission sweep as well as the peak memory of one bridge batch.
const MAX_SCORED_POSITIONS: usize = 512;
const MIN_GAIN: f32 = 0.1;
const UNLINKED: usize = 32;

pub(super) fn source(segments: &str, from: &str, to: &str) -> Option<String> {
    let lang = |s: &str| s.len() == 2 && s.bytes().all(|c| c.is_ascii_lowercase());
    if !lang(from) || !lang(to) || from == to || segments.len() > 4096 {
        return None;
    }
    let mut fields = segments.split('\x1f');
    let count = fields.clone().count();
    if !(2..=32).contains(&count) || fields.any(|s| s.is_empty() || s.chars().any(char::is_control))
    {
        return None;
    }
    Some(segments.replace('\x1f', ""))
}

fn items(text: &str) -> Option<Vec<Range<usize>>> {
    if text.chars().count() > 192 {
        return None;
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for r in crate::cpu::fixed::lexical(text) {
        // Keep apostrophes inside words in the same scoring unit.
        let n = ranges.len();
        if n >= 2
            && ranges[n - 2].end == ranges[n - 1].start
            && ranges[n - 1].end == r.start
            && matches!(&text[ranges[n - 1].clone()], "'" | "’")
            && text[ranges[n - 2].clone()].ends_with(char::is_alphabetic)
            && text[r.clone()].starts_with(char::is_alphabetic)
        {
            ranges.pop();
            ranges[n - 2].end = r.end;
        } else {
            ranges.push(r);
        }
    }
    (1..=MAX_ITEMS).contains(&ranges.len()).then_some(ranges)
}

fn pack(tokens: &[String]) -> Option<CString> {
    if tokens.is_empty()
        || tokens.len() > MAX_TOKENS
        || tokens.iter().any(|t| t.is_empty() || t.contains('\x1f'))
    {
        return None;
    }
    CString::new(tokens.join("\x1f")).ok()
}

// Require the original byte offsets on both sides. A normalized or unknown
// piece must never shift a style onto an adjacent word.
fn offsets(tokens: &[String], text: &str) -> Option<Vec<Range<usize>>> {
    let mut cursor = 0;
    let mut result = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let piece = token.replace('▁', " ");
        let visible = if i == 0 {
            piece.strip_prefix(' ').unwrap_or(&piece)
        } else {
            &piece
        };
        let end = cursor + visible.len();
        if text.get(cursor..end)? != visible {
            return None;
        }
        result.push(cursor..end);
        cursor = end;
    }
    (cursor == text.len()).then_some(result)
}

struct Phrase<'a> {
    text: &'a str,
    lang: &'a str,
    units: Vec<Range<usize>>,
}

impl<'a> Phrase<'a> {
    fn new(text: &'a str, lang: &'a str) -> Option<Self> {
        Some(Self {
            text,
            lang,
            units: items(text)?,
        })
    }

    fn unit(&self, i: usize) -> &str {
        &self.text[self.units[i].clone()]
    }
}

// Row i measures how much removing input item i lowers the mean log
// probability of each output item. Generation has already finished.
fn matrix(
    sp: &SentencePieceProcessor,
    score: Score,
    input: &Phrase,
    output: &Phrase,
) -> Option<Vec<Vec<f32>>> {
    let tokens = sp.encode(output.text).ok()?;
    let target = pack(&tokens)?;
    if tokens.len() * (input.units.len() + 1) > MAX_SCORED_POSITIONS {
        return None;
    }
    if sp.decode(&tokens).ok()? != output.text {
        return None;
    }
    let spans = offsets(&tokens, output.text)?;
    let mut columns = Vec::new();
    for word in &output.units {
        let first = spans.iter().position(|s| s.end > word.start)?;
        let last = spans.iter().rposition(|s| s.start < word.end)?;
        columns.push(first..last + 1);
    }
    let encode = |text: &str| {
        let mut pieces = sp.encode(&format!("<2{}> {text}", output.lang)).ok()?;
        pieces.push("</s>".into());
        pack(&pieces)
    };
    let tokens_in = sp.encode(input.text).ok()?;
    if sp.decode(&tokens_in).ok()? != input.text {
        return None;
    }
    let mut batch = vec![encode(input.text)?];
    for range in &input.units {
        let mut reduced = input.text.to_owned();
        reduced.replace_range(range.clone(), "");
        batch.push(encode(&reduced)?);
    }
    let inputs: Vec<_> = batch.iter().map(|s| s.as_ptr()).collect();
    let width = tokens.len();
    let mut scores = vec![f32::NAN; inputs.len() * width];
    // The packed strings live through this synchronous call. The bridge
    // checks target identity and writes one width-sized row per input.
    if !unsafe {
        score(
            inputs.as_ptr(),
            inputs.len(),
            target.as_ptr(),
            scores.as_mut_ptr(),
            width,
        )
    } || scores.iter().any(|v| !v.is_finite())
    {
        return None;
    }
    let (full, rows) = scores.split_at(width);
    Some(
        rows.chunks_exact(width)
            .map(|row| {
                columns
                    .iter()
                    .map(|ids| {
                        ids.clone().map(|j| full[j] - row[j]).sum::<f32>() / ids.len() as f32
                    })
                    .collect()
            })
            .collect(),
    )
}

fn winner(values: impl Iterator<Item = f32>, margin: f32) -> Option<usize> {
    let (mut top, mut next, mut index) = (0.0, 0.0_f32, 0);
    for (i, v) in values.enumerate() {
        if !v.is_finite() {
            return None;
        }
        if v > top {
            (top, next, index) = (v, top, i);
        } else {
            next = next.max(v);
        }
    }
    (top > MIN_GAIN && top - next > margin).then_some(index)
}

fn assign(
    src: &Phrase,
    dst: &Phrase,
    owners: &[usize],
    mut reverse: Vec<Vec<f32>>,
    forward: impl FnOnce() -> Option<Vec<Vec<f32>>>,
) -> Option<Vec<Option<usize>>> {
    // Punctuation can compete only with identical punctuation. Its score
    // often reflects sentence completion rather than a nearby noun.
    for (j, row) in reverse.iter_mut().enumerate() {
        for (i, value) in row.iter_mut().enumerate() {
            let (a, b) = (src.unit(i), dst.unit(j));
            if a != b && !(a.chars().any(char::is_alphabetic) && b.chars().any(char::is_alphabetic))
            {
                *value = 0.;
            }
        }
    }
    let mut candidates = vec![Vec::new(); dst.units.len()];
    for i in 0..src.units.len() {
        if let Some(j) = winner(reverse.iter().map(|row| row[i]), 0.) {
            candidates[j].push(i);
        }
    }
    // No tie-break is needed if every candidate belongs to one source field.
    for choices in &mut candidates {
        if choices
            .windows(2)
            .all(|pair| owners[pair[0]] == owners[pair[1]])
        {
            choices.truncate(1);
        }
    }
    if candidates.iter().all(|v| v.len() == 1) {
        return Some(candidates.into_iter().map(|mut v| v.pop()).collect());
    }
    let forward = forward()?;
    Some(
        candidates
            .iter()
            .enumerate()
            .map(|(j, choices)| {
                match choices.as_slice() {
                    &[i] => Some(i),
                    [] => {
                        let i = winner(forward.iter().map(|row| row[j]), 0.)?;
                        if !src.unit(i).chars().any(char::is_alphabetic)
                            || !dst.unit(j).chars().any(char::is_alphabetic)
                        {
                            return None;
                        }
                        // A second target word needs independent evidence. For
                        // isolated words require a twofold reverse likelihood
                        // ratio. In a phrase several words can support one field.
                        let field = owners[i];
                        let supported = forward.iter().enumerate().any(|(k, row)| {
                            k != i
                                && owners[k] == field
                                && row[j] > MIN_GAIN
                                && src.unit(k).chars().any(char::is_alphabetic)
                        });
                        let margin = if supported {
                            0.
                        } else {
                            std::f32::consts::LN_2
                        };
                        let k = winner(reverse[j].iter().copied(), margin)?;
                        (owners[k] == field).then_some(i)
                    }
                    _ => {
                        // Several source words collapsed into one. Require a unique
                        // winner supported by both directions, otherwise abstain.
                        let k = winner(
                            choices
                                .iter()
                                .map(|&i| reverse[j][i] * forward[i][j].max(0.)),
                            0.,
                        )?;
                        Some(choices[k])
                    }
                }
            })
            .collect(),
    )
}

fn owners(segments: &str, src: &Phrase) -> Vec<usize> {
    let mut fields = Vec::new();
    for (id, field) in segments.split('\x1f').enumerate() {
        fields.extend(std::iter::repeat_n(id, field.len()));
    }
    src.units
        .iter()
        .map(|range| {
            let ids = &fields[range.clone()];
            if ids.iter().all(|&id| id == ids[0]) {
                ids[0]
            } else {
                UNLINKED
            }
        })
        .collect()
}

fn runs(owners: &[usize], dst: &Phrase, links: &[Option<usize>]) -> String {
    let mut runs = Vec::<String>::new();
    let mut previous = None;
    for (j, (&link, range)) in links.iter().zip(&dst.units).enumerate() {
        let id = link.map_or(UNLINKED, |i| owners[i]);
        if previous != Some(id) {
            runs.push(format!("{id}:"));
            previous = Some(id);
        }
        let start = if j == 0 { 0 } else { range.start };
        let end = dst.units.get(j + 1).map_or(dst.text.len(), |r| r.start);
        runs.last_mut().unwrap().push_str(&dst.text[start..end]);
    }
    runs.join("\x1f")
}

pub(super) fn transfer(
    sp: &SentencePieceProcessor,
    score: Score,
    from: &str,
    to: &str,
    segments: &str,
    source: &str,
    target: &str,
) -> Option<String> {
    let src = Phrase::new(source, from)?;
    let dst = Phrase::new(target, to)?;
    let owners = owners(segments, &src);
    let reverse = matrix(sp, score, &dst, &src)?;
    let links = assign(&src, &dst, &owners, reverse, || {
        matrix(sp, score, &src, &dst)
    })?;
    Some(runs(&owners, &dst, &links))
}
