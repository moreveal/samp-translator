//! Decode OpenAI-compatible SSE events. The scanner only locates complete JSON
//! rows. Both the early and final paths use the same serde decoder and checks.
use super::{RESPONSE_BYTES, Row, Value, json};
use std::io::{BufRead, BufReader, Read};

#[derive(Default)]
struct Rows {
    stack: Vec<u8>,
    quote: Option<usize>,
    escape: bool,
    translations_key: bool,
    in_rows: bool,
    start: Option<usize>,
    colon: Option<usize>,
}

impl Rows {
    fn finish(&mut self, data: &[u8]) -> Option<Row> {
        let start = self.start.take()?;
        if self.stack == b"{[" {
            return serde_json::from_slice(&data[start..]).ok();
        }
        let colon = self.colon.take()?;
        let key: String = serde_json::from_slice(&data[start..colon]).ok()?;
        Row::keyed(&key, serde_json::from_slice(&data[colon + 1..]).ok()?)
    }

    fn scan(&mut self, data: &[u8], from: usize, mut emit: impl FnMut(Row)) -> Result<(), u32> {
        for i in from..data.len() {
            let byte = data[i];
            if let Some(start) = self.quote {
                if self.escape {
                    self.escape = false;
                } else if byte == b'\\' {
                    self.escape = true;
                } else if byte == b'"' {
                    if self.stack == b"{" {
                        self.translations_key = &data[start..i] == b"translations";
                    } else if self.in_rows && self.stack == b"{{" && self.colon.is_some()
                        && let Some(row) = self.finish(&data[..=i])
                    {
                        emit(row);
                    }
                    self.quote = None;
                }
                continue;
            }
            match byte {
                b'"' => self.quote = Some(i + 1),
                b':' if self.in_rows && self.stack == b"{{" => self.colon = Some(i),
                b',' if self.in_rows && self.stack == b"{{" => {
                    self.start = Some(i + 1);
                    self.colon = None;
                }
                b'{' | b'[' => {
                    if self.stack.len() >= 64 { return Err(12); }
                    if self.stack == b"{" {
                        self.in_rows = self.translations_key;
                        self.translations_key = false;
                        self.start = (self.in_rows && byte == b'{').then_some(i + 1);
                        self.colon = None;
                    } else if self.in_rows && self.stack == b"{[" {
                        self.start = Some(i);
                    }
                    self.stack.push(byte);
                }
                b'}' | b']' => {
                    let open = if byte == b'}' { b'{' } else { b'[' };
                    if self.stack.pop() != Some(open) { return Err(12); }
                    if self.in_rows && self.stack.len() == 2
                        && let Some(row) = self.finish(&data[..=i])
                    {
                        emit(row);
                    }
                    if self.stack.len() < 2 { self.in_rows = false; }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub(crate) fn read(
    reader: impl Read, inputs: &[String], publish: &dyn Fn(usize, String),
) -> Result<Value, u32> {
    // Bound the protocol overhead separately from decoded model output.
    const WIRE_LIMIT: u64 = 8 * 1024 * 1024;
    let mut reader = BufReader::new(reader.take(WIRE_LIMIT + 1));
    let mut line = Vec::new();
    let mut event = Vec::new();
    let mut content = String::new();
    let mut rows = Rows::default();
    let mut seen = vec![false; inputs.len()];
    let mut usage = Value::Null;
    let mut stopped = false;
    loop {
        line.clear();
        let eof = reader.read_until(b'\n', &mut line).map_err(|_| 13u32)? == 0;
        if reader.get_ref().limit() == 0 { return Err(12); }
        let line = line.trim_ascii_end();
        if let Some(data) = line.strip_prefix(b"data:") {
            if !event.is_empty() { event.push(b'\n'); }
            event.extend_from_slice(data.trim_ascii_start());
            if event.len() > RESPONSE_BYTES * 8 { return Err(12); }
            continue;
        }
        if !line.is_empty() { continue; } // comments and event metadata
        if event.is_empty() {
            if !eof { continue; }
            if stopped { break; }
            return Err(13);
        }
        if event == b"[DONE]" { break; }
        let frame: Value = serde_json::from_slice(&event).map_err(|_| 12u32)?;
        event.clear();
        if !frame["error"].is_null() { return Err(13); }
        if !frame["usage"].is_null() { usage = frame["usage"].clone(); }
        let Some(choice) = frame["choices"].as_array().and_then(|v| v.first()) else { continue };
        if choice["index"].as_u64().unwrap_or(0) != 0 { continue; }
        let delta = &choice["delta"];
        if delta["refusal"].as_str().is_some_and(|s| !s.is_empty())
            || delta["tool_calls"].as_array().is_some_and(|a| !a.is_empty())
            || !delta["function_call"].is_null()
        {
            return Err(12);
        }
        if let Some(piece) = delta["content"].as_str().filter(|s| !s.is_empty()) {
            let offset = content.len();
            if stopped || offset + piece.len() > RESPONSE_BYTES { return Err(12); }
            content.push_str(piece);
            if !inputs.is_empty() {
                rows.scan(content.as_bytes(), offset, |row| {
                    let Some((id, translation)) = row.parts() else { return };
                    let Some(input) = inputs.get(id) else { return };
                    if !std::mem::replace(&mut seen[id], true)
                        && let Some(text) = translation.and_then(|t| t.checked(input).ok())
                    {
                        publish(id, text);
                    }
                })?;
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            if reason != "stop" { return Err(12); }
            stopped = true;
        }
    }
    if !stopped { return Err(13); }
    Ok(json!({"choices":[{"message":{"content":content},"finish_reason":"stop"}],"usage":usage}))
}
