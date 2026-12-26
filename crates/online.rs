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
