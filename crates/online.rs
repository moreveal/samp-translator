use serde::{Deserialize, Serialize};

// The numeric IDs are persisted. Append new providers only.
pub const BASE: [&str; 17] = [
    "",
    "https://translate.api.cloud.yandex.net/translate/v2",
    "https://api.openai.com/v1",
    "https://api.deepseek.com",
    "https://openrouter.ai/api/v1",
    "https://generativelanguage.googleapis.com/v1beta/openai",
    "https://api.groq.com/openai/v1",
    "",
    "http://127.0.0.1:11434/v1",
    "http://127.0.0.1:1234/v1",
    "",
    "https://api-free.deepl.com/v2",
    "https://api.deepl.com/v2",
    "https://translation.googleapis.com/language/translate/v2",
    "",
    "", // Reserved for the persisted CPU fallback ID.
    "https://translate.yandex.net/api/v1/tr.json",
];
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub struct Profile {
    pub id: usize,
    pub url: String,
    pub key: String,
    pub model: String,
    pub tokens: u32,
    // 0 strict schema, 1 JSON object, 2 plain
    pub format: u8,
    pub completion_limit: bool,
}
impl Profile {
    #[allow(dead_code)]
    pub fn preset(id: usize) -> Self {
        Self {
            id,
            url: BASE[id].into(),
            tokens: if (2..=10).contains(&id) { LLM_TOKENS } else { 256 },
            format: if id == 3 { 1 } else { 0 },
            completion_limit: matches!(id, 2 | 10),
            ..Default::default()
        }
    }
    pub fn valid(&self) -> bool {
        self.id > 0
            && self.id < BASE.len()
            && (BASE[self.id].is_empty() || self.url == BASE[self.id])
            && self.url.len() < 512
            && self.key.len() < 1024
            && self.model.len() < 256
            && self.format <= 2
            && (32..=LLM_TOKENS).contains(&self.tokens)
            && !self.key.chars().any(char::is_control)
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[allow(dead_code)]
pub struct Route {
    pub profile: Profile,
    pub pair: String,
    pub probe: bool,
    #[serde(default)]
    pub catalog: bool,
    pub fallback: Option<Profile>,
    pub cpu: bool,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advice: Option<String>,
    // Validated fragments of an incomplete command row. Kept only for the
    // scheduled retry, never exposed as a displayable translation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partial: Vec<Option<String>>,
    pub models: Vec<String>,
    pub retry: u32,
    pub status: u32,
    pub ms: u32,
    pub tokens: u64,
    pub text: String,
    pub backup: bool,
}

// Bound request size independently of the model's completion allowance.
pub const LLM_TOKENS: u32 = 16_384;
pub const BATCH_SIZE: usize = 256;
pub const LLM_INPUT_BYTES: usize = 16 * 1024;
pub const RESPONSE_BYTES: usize = 64 * 1024;
pub const FIELD_BYTES: usize = 1024;
pub const LLM_FIELD_BYTES: usize = 8192;

// Native arrays have positional results. Reserve space for two-byte JSON
// escaping and an object wrapper for every accepted field.
pub fn array_field(provider: usize) -> Option<&'static str> {
    match provider {
        1 => Some("texts"),
        11 | 12 => Some("text"),
        13 | 14 => Some("q"),
        _ => None,
    }
}
pub fn group_limit(provider: usize) -> usize {
    if array_field(provider).is_some() {
        RESPONSE_BYTES / (2 * FIELD_BYTES + 64)
    } else if (2..=10).contains(&provider) {
        BATCH_SIZE
    } else {
        1
    }
}
// Two background requests, one foreground translation and one explicit send.
pub const PARALLEL: usize = 4;

// Only server text displayed to the player. Never include a draft, a dialog
// reply, the private collection queue or the dictionary translation editor.
pub fn incoming_surface(surface: u16) -> bool {
    matches!(surface, 1 | 2 | 4 | 8 | 16 | 32 | 256)
}

// A slash between letters or digits can be ordinary text (a unit or ratio).
// Native translation APIs receive command-free fragments. LLM fields can
// contain command lists. The editor separately rejects executable replies.
pub fn valid_online_text(source: &str, text: &str) -> bool {
    text.len() <= FIELD_BYTES && valid_field(source, text, false)
}

pub fn valid_llm_text(source: &str, text: &str) -> bool {
    use samp_text::Document;
    valid_field(source, text, true)
        && (!(source.contains('/') || text.contains('/'))
            || Document::commands_in(source).eq(Document::commands_in(text)))
}

fn valid_field(source: &str, text: &str, llm: bool) -> bool {
    if text.len() > LLM_FIELD_BYTES || text.trim().is_empty() {
        return false;
    }
    if (source.contains(['{', '}']) || text.contains(['{', '}']))
        && !brace_labels(source).is_some_and(|expected| brace_labels(text) == Some(expected))
    {
        return false;
    }
    for (i, c) in text.char_indices() {
        if c.is_control() {
            return false;
        }
        if c == '/' && !(llm && source.contains('/')) {
            let left = &text[..i];
            let right = &text[i + 1..];
            let ratio = |a: &str, b: &str| a.ends_with(|c: char| c.is_ascii_digit())
                && b.starts_with(|c: char| c.is_ascii_digit());
            if !(left.ends_with(char::is_alphabetic) && right.starts_with(char::is_alphabetic)
                || ratio(left, right)
                || left.strip_suffix(' ').zip(right.strip_prefix(' '))
                    .is_some_and(|(a, b)| ratio(a, b) && source.contains(" / ")))
            {
                return false;
            }
        }
    }
    true
}

// Plain labels can occur inside a natural sentence. Accept them only when
// the model copied each one exactly, without adding markup or changing order.
fn brace_labels(mut text: &str) -> Option<Vec<&str>> {
    let mut labels = Vec::new();
    while let Some(start) = text.find(['{', '}']) {
        let (label, rest) = text[start..].strip_prefix('{')?.split_once('}')?;
        if label.is_empty()
            || !label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || (matches!(label.len(), 6 | 8) && label.bytes().all(|c| c.is_ascii_hexdigit()))
        {
            return None;
        }
        labels.push(label);
        text = rest;
    }
    Some(labels)
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Field {
    #[serde(default)]
    pub document: u32,
    pub role: Role,
    pub row: usize,
    pub column: usize,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Title, Button, Header, Cell, Body,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reference {
    pub text: String,
    pub prefix: Option<String>,
    pub field: Option<Field>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandBudget {
    pub bytes: usize,
    pub page: u32,
    pub compact: bool,
}

// Keys are row indices in the retry batch, not IDs from the original response.
pub type PartialRows = std::collections::BTreeMap<usize, Vec<Option<String>>>;

#[derive(Serialize, Deserialize)]
pub struct Batch {
    // At most one route-local example. Never part of the target text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example: Option<[String;2]>,
    #[serde(default, skip_serializing_if = "PartialRows::is_empty")]
    pub retry: PartialRows,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dictionary: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandBudget>,
    pub id: u64,
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Option<Field>>,
    #[serde(default)]
    pub surface: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<Reference>,
}

#[derive(Serialize, Deserialize)]
pub struct BatchResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<FieldStats>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<[String; 3]>,
    pub id: u64,
    pub replies: Vec<Reply>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct FieldStats {
    pub keyed: bool,
    pub expected: usize,
    pub missing: usize,
    pub invalid: usize,
    pub commands: usize,
    pub empty: usize,
    pub wrong_type: usize,
    pub duplicate: usize,
    pub parsed: bool,
}

// An incoming row can be displayed before the final batch report. The job
// remains live for accounting, dictionary updates and any unanswered IDs.
#[derive(Serialize, Deserialize)]
pub struct ReadyRow {
    pub id: u64,
    pub index: usize,
    pub text: String,
}
