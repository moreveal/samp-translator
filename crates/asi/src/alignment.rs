//! Internal worker protocol. Only natural text reaches the tokenizer.
//! Each returned run references the source segment that contributed its style.
use crate::service::Service;
use samp_text::{Document, Kind};
pub const ALIGNED: char = '\x1e';
const SEP: char = '\x1f';

fn decode<'a>(value: &'a str, count: usize) -> Option<Vec<(usize, &'a str)>> {
    let mut result = Vec::new();
    for part in value.split(SEP) {
        let (id, body) = part.split_once(':')?;
        let i = id.parse().ok()?;
        if i >= count || body.is_empty() || body.chars().any(char::is_control) {
            return None;
        }
        result.push((i, body));
    }
    Some(result)
}
pub fn validate(key: &str, value: &str) -> bool {
    let count = key.split(SEP).count();
    let Some(runs) = decode(value, count) else {
        return false;
    };
    let visible: String = runs.iter().map(|(_, s)| *s).collect();
    crate::service::valid_translation(&visible)
        && runs.iter().any(|(i, _)| *i > 0)
        && (1..count.saturating_sub(1)).all(|i| runs.iter().any(|(j, _)| i == *j))
}
pub fn styled(doc: &Document, svc: &mut Service) -> Option<Vec<(Option<u32>, String)>> {
    if svc.shared || doc.text().trim_start().starts_with('/') {
        return None;
    }
    let split = svc.structure.observe(1, doc);
    let mut color = None;
    let mut styles = Vec::new();
    let mut text = Vec::new();
    for (k, v) in doc.spans() {
        match k {
            Kind::Color(c) => color = Some(c),
            Kind::Text
                if v.chars().any(char::is_alphabetic) && !v.chars().any(char::is_control) =>
            {
                styles.push(color);
                text.push(v);
            }
            _ => return None,
        }
    }
    if let Some(i) = split
        && text.len() == 1
        && text[0] == doc.text()
        && let Some((a, b)) = doc.text().split_at_checked(i)
    {
        text = vec![a, b];
        styles.push(styles[0]);
    }
    if !(2..=32).contains(&styles.len()) {
        return None;
    }
    let key = format!("{ALIGNED}{}", text.join("\x1f"));
    if svc.failed.contains(&key) {
        return None;
    }
    svc.request(&key);
    let Some(result) = svc.cache.get(&key) else {
        return Some(Vec::new());
    };
    let runs = decode(result, styles.len())?;
    if let Some(i) = split
        && styles.len() == 2
        && styles[0] == styles[1]
    {
        let target: String = runs
            .iter()
            .filter(|(index, _)| *index == 1)
            .map(|(_, s)| *s)
            .collect();
        svc.structure.aligned(
            doc.text(),
            i,
            (!target.is_empty()).then_some(target.as_str()),
        );
    }
    Some(
        runs.into_iter()
            .map(|(i, v)| (styles[i], v.to_owned()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_invalid_alignment() {
        let key = "\x1eone\x1ftwo";
        assert!(validate(key, "1:two\x1f0: one"));
        for bad in [
            "0:one",
            "1:/cmd\x1f0:one",
            "2:x\x1f0:one",
            "0:{00FF00}\x1f1:two",
        ] {
            assert!(!validate(key, bad));
        }
    }
}
