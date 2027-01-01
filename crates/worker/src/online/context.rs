//! Charge the final JSON including schema, system text and nested escaping.
use serde_json::{Value, json};
use std::collections::HashSet;
const WINDOW: usize = 32768;

fn words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect()
}

pub(super) fn fit(body: &mut Value, reserve: usize) {
    let budget = WINDOW.saturating_sub(reserve);
    if body.to_string().len() <= budget {
        return;
    }
    let Some(mut input) = body["messages"][1]["content"]
        .as_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
    else {
        return;
    };
    let Some(rows) = input
        .pointer_mut("/context/references")
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let rows = std::mem::take(rows);
    body["messages"][1]["content"] = json!(input.to_string());
    let mut left = budget.saturating_sub(body.to_string().len());
    let target = words(&input["target"].to_string());
    let recent = (0..rows.len()).rev();
    let mut priority: Vec<_> = recent
        .clone()
        .filter(|&i| !rows[i]["field"].is_null())
        .collect();
    let mut matches: Vec<_> = recent
        .clone()
        .filter_map(|i| {
            let score = words(rows[i]["text"].as_str()?)
                .intersection(&target)
                .count();
            (score > 0).then_some((score, i))
        })
        .collect();
    matches.sort_unstable();
    // Alternate recent lines with older matches and their immediate neighbors.
    let mut matches = matches.into_iter().rev();
    for i in recent {
        priority.push(i);
        if let Some((_, j)) = matches.next() {
            priority.push(j);
            if j > 0 {
                priority.push(j - 1)
            }
            if j + 1 < rows.len() {
                priority.push(j + 1)
            }
        }
    }
    let mut keep = vec![false; rows.len()];
    let mut comma = 0;
    for i in priority {
        if keep[i] {
            continue;
        }
        let cost = json!(rows[i].to_string()).to_string().len() - 2 + comma;
        if cost <= left {
            left -= cost;
            keep[i] = true;
            comma = 1
        }
    }
    input["context"]["references"] = rows
        .into_iter()
        .zip(keep)
        .filter_map(|(r, k)| k.then_some(r))
        .collect();
    body["messages"][1]["content"] = json!(input.to_string());
}

#[test]
fn budget_includes_schema_escaping_and_reserve() {
    let rows: Vec<_> = (0..50)
        .map(|i| json!({"text":format!("row {i} {}",if i==7{"station"}else{"\"\\\n"})}))
        .collect();
    let input = json!({"target":"station","context":{"references":rows}});
    let mut body = json!({"messages":[{},{"content":input.to_string()}],"schema":"x".repeat(900)});
    let original = body.clone();
    fit(&mut body, 100);
    assert_eq!(body, original);
    fit(&mut body, WINDOW - 1300);
    assert!(body.to_string().len() <= 1300);
    let result: Value =
        serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
    let kept = result["context"]["references"].as_array().unwrap();
    for i in [6, 7, 8, 49] {
        assert!(kept.contains(&rows[i]))
    }
    assert!(kept.len() < rows.len());
}

#[test]
fn dialog_body_precedes_matching_chat() {
    let prompt = json!({"field":{"role":"body"},"text":"Choose a destination"});
    let input = json!({"target":"station","context":{"references":[prompt,{"text":"station ".repeat(10)}]}});
    let mut body = json!({"messages":[{},{"content":input.to_string()}]});
    let limit = body.to_string().len() - 60;
    fit(&mut body, WINDOW - limit);
    let result: Value =
        serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(result["context"]["references"], json!([prompt]));
}
