//! A command row has read-only source runs and editable prose fields. The
//! model sees both. It never has to reconstruct commands, spacing or colors.
use super::{Run, Translation, valid_llm_text};
use samp_text::Document;
use std::ops::Range;

pub(super) struct Prose<'a> {
    runs: Vec<&'a str>,
    fields: Vec<(usize, Range<usize>)>,
}

impl<'a> Prose<'a> {
    pub fn new(input: &'a str) -> Option<Self> {
        if !input.contains('/') {
            return None;
        }
        let runs: Vec<_> = match input.strip_prefix('\x1e') {
            Some(body) => body.split('\x1f').collect(),
            None => vec![input],
        };
        // A style boundary can fall in the middle of a command.
        let visible = runs.concat();
        let mut commands = Document::command_ranges(&visible).peekable();
        commands.peek()?;
        let mut fields = Vec::new();
        let mut offset = 0;
        for (i, run) in runs.iter().enumerate() {
            let end = offset + run.len();
            let mut cursor = offset;
            while cursor < end {
                let stop = commands.peek().map_or(end, |r| r.start.min(end));
                if cursor < stop {
                    let text = &visible[cursor..stop];
                    let body = text.trim();
                    if body.chars().any(char::is_alphabetic) {
                        let start = cursor - offset + text.len() - text.trim_start().len();
                        fields.push((i, start..start + body.len()));
                    }
                }
                if stop == end { break; }
                cursor = commands.peek()?.end;
                if cursor <= end { commands.next(); }
            }
            offset = end;
        }
        // A list containing only commands still has a source document.
        // It contributes context, but no editable fields.
        Some(Self { runs, fields })
    }

    pub fn strings(&self) -> Vec<&str> {
        self.fields.iter().map(|(i, r)| &self.runs[*i][r.clone()]).collect()
    }

    pub fn compose(&self, strings: &[Option<String>]) -> Option<Translation> {
        if strings.len() != self.fields.len() { return None; }
        let mut fields = self.fields.iter().zip(strings).peekable();
        let mut output = Vec::with_capacity(self.runs.len());
        for (source, run) in self.runs.iter().enumerate() {
            let mut text = String::new();
            let mut cursor = 0;
            while let Some(((_, range), value)) = fields.next_if(|((i, _), _)| *i == source) {
                let value = value.as_deref()?;
                if !valid_llm_text(&run[range.clone()], value) { return None; }
                text.push_str(&run[cursor..range.start]);
                text.push_str(value.trim());
                cursor = range.end;
            }
            text.push_str(&run[cursor..]);
            output.push(Run { source, text });
        }
        Some(Translation::Styled(output))
    }
}

/// One ordinary translation ID per editable field. The model never has to
/// switch output formats between a heading and a colored command list.
pub(super) struct Plan<'a> {
    pub inputs: Vec<String>,
    pub owners: Vec<usize>,
    rows: Vec<(&'a str, Range<usize>, Option<Prose<'a>>)>,
}

impl<'a> Plan<'a> {
    pub fn new(items: &'a [String], split: bool) -> Self {
        let mut plan = Self { inputs: vec![], owners: vec![], rows: vec![] };
        for (i, input) in items.iter().enumerate() {
            let start = plan.inputs.len();
            let prose = if split { Prose::new(input) } else { None };
            if let Some(fields) = &prose {
                plan.inputs.extend(fields.strings().into_iter().map(str::to_owned));
            } else {
                plan.inputs.push(input.clone());
            }
            plan.owners.resize(plan.inputs.len(), i);
            plan.rows.push((input, start..plan.inputs.len(), prose));
        }
        plan
    }

    pub fn has_commands(&self) -> bool {
        self.rows.iter().any(|(_, _, prose)| prose.is_some())
    }

    pub fn originals(&self) -> impl Iterator<Item = (Range<usize>, String)> + '_ {
        self.rows.iter().filter_map(|(original, ids, prose)| {
            prose.as_ref()?;
            Some((ids.clone(), original.trim_start_matches('\x1e').replace('\x1f', "")))
        })
    }

    pub fn finish(&self, index: usize, answers: &[Option<String>]) -> Option<String> {
        let (input, ids, prose) = &self.rows[index];
        let parts = if ids.is_empty() { &[] } else { answers.get(ids.clone())? };
        match prose {
            Some(p) => p.compose(parts)?.checked(input),
            None => parts[0].clone(),
        }
    }
}
