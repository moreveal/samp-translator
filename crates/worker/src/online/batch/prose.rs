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
        (!fields.is_empty()).then_some(Self { runs, fields })
    }

    pub fn strings(&self) -> Vec<&str> {
        self.fields.iter().map(|(i, r)| &self.runs[*i][r.clone()]).collect()
    }

    pub fn compose(self, strings: Vec<String>) -> Option<Translation> {
        if strings.len() != self.fields.len() { return None; }
        let mut fields = self.fields.into_iter().zip(strings).peekable();
        let mut output = Vec::with_capacity(self.runs.len());
        for (source, run) in self.runs.into_iter().enumerate() {
            let mut text = String::new();
            let mut cursor = 0;
            while let Some(((_, range), value)) = fields.next_if(|((i, _), _)| *i == source) {
                if !valid_llm_text(&run[range.clone()], &value) { return None; }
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
