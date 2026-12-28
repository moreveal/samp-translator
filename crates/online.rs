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
            tokens: 256,
            format: if id == 3 { 1 } else { 0 },
            completion_limit: id == 2,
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
            && (32..=4096).contains(&self.tokens)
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
    pub models: Vec<String>,
    pub retry: u32,
    pub status: u32,
    pub ms: u32,
    pub tokens: u64,
    pub text: String,
    pub backup: bool,
}

pub const BATCH_SIZE: usize = 8;
pub const PARALLEL: usize = 4;

// A slash between letters or digits can be ordinary text (a unit or ratio).
// A leading slash, a command after whitespace or punctuation, and markup
// must never enter a translated field. Use the same rule on both IPC ends.
pub fn valid_online_text(source: &str, text: &str) -> bool {
    if text.len() > 1024 || text.trim().is_empty() {
        return false;
    }
    if (source.contains(['{', '}']) || text.contains(['{', '}']))
        && !brace_labels(source).is_some_and(|expected| brace_labels(text) == Some(expected))
    {
        return false;
    }
    let mut chars = text.chars().peekable();
    let mut previous = ' ';
    while let Some(c) = chars.next() {
        if c.is_control() {
            return false;
        }
        if c == '/'
            && !chars.peek().is_some_and(|next| {
                (previous.is_alphabetic() && next.is_alphabetic())
                    || (previous.is_ascii_digit() && next.is_ascii_digit())
            })
        {
            return false;
        }
        previous = c;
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

#[derive(Serialize, Deserialize)]
pub struct Batch {
    pub id: u64,
    pub items: Vec<String>,
}

#[derive(Serialize, Deserialize)]
pub struct BatchResult {
    pub id: u64,
    pub replies: Vec<Reply>,
}
