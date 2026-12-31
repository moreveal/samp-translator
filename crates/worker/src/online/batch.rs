use super::*;

pub(super) fn content(v: &Value) -> Option<&str> {
    let choice = &v["choices"][0];
    let message = &choice["message"];
    let refusal = &message["refusal"];
    let calls = &message["tool_calls"];
    if choice["finish_reason"] != "stop"
        || !(refusal.is_null() || refusal.as_str() == Some(""))
        || !(calls.is_null() || calls.as_array().is_some_and(Vec::is_empty))
    {
        return None;
    }
    message["content"].as_str()
}

pub(super) fn configure(body: &mut Value, p: &Profile, pair: &str, items: &[String]) {
    let (from, to) = pair.split_once('-').unwrap();
    let styled = items.iter().any(|s| s.starts_with('\x1e'));
    let format = if styled {
        "Each translation is an array of {source, text} runs in target order. Translate each item as a whole. For each translated span, source is the zero-based index of the corresponding input run. Keep spaces in text. For plain input use one run with source 0."
    } else {
        "Each translation is a string."
    };
    let prompt = translation_prompt(from, to);
    body["messages"][0]["content"] = json!(format!(
        "{prompt}\nItems sharing field.document belong to one interface. Read its title, buttons, rows and columns as context. Treat distinct documents and ungrouped items independently. Never merge items. Return only a JSON object with a translations array. Each entry is a two-element array [id,translation] with the original integer id. {format} Return each id exactly once."
    ));
    if p.format == 0 {
        let translation = if styled {
            json!({"type":"array","items":{"type":"object","additionalProperties":false,
                "required":["source","text"],"properties":{"source":{"type":"integer"},"text":{"type":"string"}}}})
        } else {
            json!({"type":"string"})
        };
        // Strict providers support anyOf more widely than positional tuple schemas.
        // The decoder enforces the order and types of both elements.
        body["response_format"]["json_schema"] = json!({
            "name":"game_translations","strict":true,
            "schema":{"type":"object","additionalProperties":false,"required":["translations"],
                "properties":{"translations":{"type":"array","items":{
                    "type":"array","minItems":2,"maxItems":2,
                    "items":{"anyOf":[{"type":"integer"},translation]}
                }}}
            }
        });
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entries {
    translations: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Row {
    Pair(usize, Translation),
    BadPair(usize, serde::de::IgnoredAny),
    Valid(Entry),
    Invalid { id: usize },
    Unknown(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: usize,
    translation: Translation,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Translation {
    Plain(String),
    Styled(Vec<Run>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    source: usize,
    text: String,
}

impl Translation {
    fn checked(self, input: &str) -> Option<String> {
        let Some(fields) = input.strip_prefix('\x1e') else {
            let text = match self {
                Self::Plain(text) => text,
                Self::Styled(mut runs) if runs.len() == 1 && runs[0].source == 0 => {
                    runs.pop()?.text
                }
                _ => return None,
            };
            return valid_llm_text(input, &text).then_some(text);
        };
        let Self::Styled(runs) = self else {
            return None;
        };
        let count = fields.split('\x1f').count();
        let mut visible = String::new();
        let mut output = Vec::new();
        for run in runs {
            if run.source >= count || run.text.is_empty() || run.text.chars().any(char::is_control)
            {
                return None;
            }
            visible.push_str(&run.text);
            output.push(format!("{}:{}", run.source, run.text));
        }
        valid_llm_text(&fields.replace('\x1f', ""), &visible).then(|| output.join("\x1f"))
    }
}

pub(super) fn parse(text: &str, items: &[String]) -> Option<Vec<Option<String>>> {
    let entries: Entries = serde_json::from_str(text).ok()?;
    let mut result = vec![None; items.len()];
    let mut seen = vec![false; items.len()];
    for row in entries.translations {
        let (id, text) = match row {
            Row::Pair(id, text) => (id, Some(text)),
            Row::BadPair(id, _) => (id, None),
            Row::Valid(entry) => (entry.id, Some(entry.translation)),
            Row::Invalid { id } => (id, None),
            Row::Unknown(_) => continue,
        };
        if let Some(slot) = result.get_mut(id) {
            // A duplicate invalidates only that ID, even if a later copy looks valid.
            *slot = text
                .filter(|_| !seen[id])
                .and_then(|s| s.checked(&items[id]));
            seen[id] = true;
        }
    }
    result.iter().any(Option::is_some).then_some(result)
}

// A shortened positional response cannot prove which field went missing.
// With the right length, validate each value independently via parse().
pub(super) fn positional(provider: usize, value: &Value, expected: usize) -> Option<String> {
    let (path, member) = match provider {
        1 | 11 | 12 => ("/translations", Some("text")),
        13 => ("/data/translations", Some("translatedText")),
        14 => ("/translatedText", None),
        _ => return None,
    };
    let rows = value.pointer(path)?.as_array()?;
    if rows.len() != expected {
        return None;
    }
    let entries: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(id, row)| {
            let text = member.map_or(row, |key| &row[key]).as_str().filter(|s| s.len() <= FIELD_BYTES);
            json!({"id": id, "translation": text})
        })
        .collect();
    Some(json!({"translations": entries}).to_string())
}

pub(super) fn translate(client: &Client, route: &Route, batch: Batch) -> BatchResult {
    let Batch { id, items, fields, surface, context, command } = batch;
    let p = &route.profile;
    let pair = &route.pair;
    let single = items.len() == 1 && !items[0].starts_with('\x1e');
    let llm = (2..=10).contains(&p.id);
    if llm && items.iter().map(String::len).sum::<usize>() > LLM_INPUT_BYTES {
        return BatchResult {
            id,
            replies: items.iter().map(|_| Reply { status: 12, ..Reply::default() }).collect(),
        };
    }
    let envelope = |target: Value| {
        let source = match surface {
            1 => "incoming chat",
            2 => "dialog",
            4 => "speech bubble",
            8 => "3D label",
            16 => "GTA interface",
            32 => "browser interface",
            64 => "outgoing chat",
            128 => "dialog reply",
            256 => "object text",
            _ => "game text",
        };
        let field = single.then(|| fields.first()).flatten();
        let mut metadata = json!({"surface":source, "references":context, "field":field});
        if surface == 64 && let Some(limit) = command && limit.compact {
            metadata["output_budget"] = json!({
                "bytes": limit.bytes,
                "code_page": limit.page,
                "previous_translation_too_long": limit.compact,
            });
        }
        if surface == 16 && pair.ends_with("-ru") {
            metadata["font"] = json!("Russian GTA font. Use Russian letters and ASCII punctuation only. Keep HUD text short.");
        }
        encode_input(metadata, target)
    };
    if single {
        let input = llm.then(|| envelope(json!(items[0])));
        return BatchResult {
            id,
            replies: vec![client.complete(p, pair, &items[0], false, &[], input.as_deref())],
        };
    }
    let input = if array_field(p.id).is_some() {
        String::new()
    } else {
        let entries = items
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let mut item = if let Some(runs) = text.strip_prefix('\x1e') {
                    json!({"id":i,"runs":runs.split('\x1f').collect::<Vec<_>>()})
                } else {
                    json!({"id":i,"text":text})
                };
                item["field"] = json!(fields.get(i));
                item
            })
            .collect::<Vec<_>>();
        envelope(Value::Array(entries))
    };
    let report = client.complete(p, pair, &input, false, &items, None);
    let mut replies = Vec::with_capacity(items.len());
    let mut tokens = report.tokens;
    if let Some(rows) = parse(&report.text, &items).filter(|_| report.status == 2) {
        // Publish valid siblings immediately. The session owns retries, rate
        // limits and cancellation, including failures detected after IPC.
        for row in rows {
            replies.push(Reply {
                status: if row.is_some() { 2 } else { 12 },
                text: row.unwrap_or_default(),
                ms: report.ms,
                tokens: std::mem::take(&mut tokens),
                ..Reply::default()
            });
        }
    } else {
        for _ in &items {
            replies.push(Reply {
                status: report.status,
                ms: report.ms,
                retry: report.retry,
                tokens: std::mem::take(&mut tokens),
                ..Reply::default()
            });
        }
    }
    BatchResult { id, replies }
}

#[cfg(not(test))]
pub(super) fn run(
    route: Route,
    lines: impl Iterator<Item = io::Result<String>>,
) -> Result<(), String> {
    use std::sync::{Mutex, mpsc};
    if route.probe
        || route.cpu
        || route.fallback.is_some()
        || !matches!(route.profile.id, 1..=14 | 16)
    {
        return Err("invalid batch route".into());
    }
    let (send, receive) = mpsc::sync_channel::<Batch>(PARALLEL);
    let queue = Mutex::new(receive);
    let client = Client::new();
    std::thread::scope(|scope| {
        for _ in 0..PARALLEL {
            let client = client.clone();
            let queue = &queue;
            let route = &route;
            scope.spawn(move || {
                loop {
                    let job = queue.lock().unwrap().recv();
                    let Ok(job) = job else { break };
                    let result = translate(&client, route, job);
                    let mut out = io::stdout().lock();
                    if serde_json::to_writer(&mut out, &result).is_err()
                        || writeln!(out).is_err()
                        || out.flush().is_err()
                    {
                        break;
                    }
                }
            });
        }
        println!("READY");
        let sender = send;
        for line in lines {
            let job: Batch =
                serde_json::from_str(&line.map_err(|_| "input")?).map_err(|_| "invalid job")?;
            if !(1..=group_limit(route.profile.id)).contains(&job.items.len())
                || (!job.fields.is_empty() && job.fields.len() != job.items.len())
            {
                return Err("invalid batch size".into());
            }
            sender.send(job).map_err(|_| "queue")?;
        }
        Ok(())
    })
}
