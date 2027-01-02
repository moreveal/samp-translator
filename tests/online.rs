use super::*;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener};

#[test]
fn game_translation_rules_survive_batch_formatting() {
    let profile = fixture(2);
    let mut body = request(&profile, "en-ru", "KEEP it low", false, None)
        .unwrap()
        .body;
    for batch in [false, true] {
        if batch {
            batch::configure(&mut body, &profile, "en-ru", &["KEEP it low".into()], Prompt::default());
        }
        let system = &body["messages"][0];
        assert_eq!(system["role"], "system");
        let prompt = system["content"].as_str().unwrap();
        assert!(prompt.starts_with(&translation_prompt("en", "ru", None)));
        for rule in [
            "GTA San Andreas",
            "native speaker",
            "idioms",
            "capitalization",
            "Never translate, transliterate or inflect names, player nicknames or @handles",
            "{labels}",
        ] {
            assert!(prompt.contains(rule), "missing {rule}");
        }
        assert!(!prompt.contains("KEEP it low"));
    }
}

#[test]
fn interface_instruction_survives_single_and_batch_formatting() {
    let profile = fixture(2);
    let options = Prompt { interface: Some(("Spanish", "Russian")), ..Prompt::default() };
    let input = "Entrada";
    let mut body = request(&profile, "es-ru", input, false, options.interface).unwrap().body;
    for batch in [false, true] {
        if batch {
            batch::configure(&mut body, &profile, "es-ru", &[input.into()], options);
        }
        let prompt = body["messages"][0]["content"].as_str().unwrap();
        assert!(prompt.contains("Spanish user interface text into Russian"));
        assert!(prompt.contains("repeated nouns"));
        assert!(prompt.contains(preservation_rules!()));
        assert!(!prompt.contains(input));
        assert_eq!(body["messages"][1]["content"], input);
    }
    let api = request(&fixture(1), "es-ru", input, false, options.interface).unwrap().body;
    assert_eq!(api["sourceLanguageCode"], "es");
    assert_eq!(api["targetLanguageCode"], "ru");
}

#[test]
fn interface_schema_binds_ids_to_integer_properties_and_rejects_malformed_rows() {
    let mut profile = fixture(10);
    profile.format = 0;
    let items = ["Clock".to_owned(), "Open".to_owned(), "Close".to_owned()];
    let ui = Prompt { interface: Some(("English", "Russian")), ..Prompt::default() };
    let schema = |p: &Profile, input: &[String], options: Prompt<'_>| {
        let mut body = request(p, "en-ru", "unused", false, options.interface).unwrap().body;
        batch::configure(&mut body, p, "en-ru", input, options);
        body
    };
    let row = |v: &Value| v["response_format"]["json_schema"]["schema"]["properties"]["translations"]["items"].clone();
    let body = schema(&profile, &items, ui);
    let entry = row(&body);
    assert_eq!(entry["type"], "object");
    assert_eq!(entry["additionalProperties"], false);
    assert_eq!(entry["required"], json!(["id","translation"]));
    assert_eq!(entry["properties"]["id"]["type"], "integer");
    assert_eq!(entry["properties"]["translation"]["type"], "string");
    assert!(body["messages"][0]["content"].as_str().unwrap().contains("original integer id"));
    let response = r#"{"translations":[{"id":2,"translation":"Закрыть"},{"id":"1","translation":"Открыть"},{"id":0,"translation":"Часы"}]}"#;
    let decoded = batch::parse(response, &items).unwrap();
    assert_eq!(decoded, [Some("Часы".into()), None, Some("Закрыть".into())]);

    let mut wire = String::new();
    for ch in response.chars() {
        let frame = json!({"choices":[{"delta":{"content":ch.to_string()}}]});
        wire.push_str(&format!("data: {frame}\n\n"));
    }
    wire.push_str("data: {\"choices\":[{\"finish_reason\":\"stop\",\"delta\":{}}]}\n\ndata: [DONE]\n\n");
    let early = std::cell::RefCell::new(Vec::new());
    let output = batch::stream::read(wire.as_bytes(), &items, &|i, s| early.borrow_mut().push((i, s))).unwrap();
    assert_eq!(early.into_inner(), [(2, "Закрыть".into()), (0, "Часы".into())]);
    assert_eq!(batch::parse(batch::content(&output).unwrap(), &items).unwrap(), decoded);

    // Do not change unrelated prompts, mixed run lists or command dictionaries.
    assert_eq!(row(&schema(&profile, &items, Prompt::default()))["type"], "array");
    assert_eq!(row(&schema(&profile, &["\x1eA\x1fB".to_owned()], ui))["type"], "array");
    let keyed = schema(&profile, &items, Prompt { keyed: true, ..ui });
    let props = &keyed["response_format"]["json_schema"]["schema"]["properties"]["translations"];
    assert_eq!(props["type"], "object");
    assert_eq!(props["required"], json!(["0","1","2"]));
    for format in [1, 2] {
        profile.format = format;
        let plain = schema(&profile, &items, ui);
        assert!(plain["response_format"]["json_schema"].is_null());
        assert!(plain["messages"][0]["content"].as_str().unwrap().contains("pairs in input order"));
    }
}

fn server(code: u16, response: String) -> (SocketAddr, std::thread::JoinHandle<(String, Value)>) {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let handle = std::thread::spawn(move || serve(&socket, code, &response));
    (addr, handle)
}
fn serve(socket: &TcpListener, code: u16, response: &str) -> (String, Value) {
    let (mut stream, peer) = socket.accept().unwrap();
    assert!(peer.ip().is_loopback());
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut head).unwrap() > 0 && head.len() < 8192)
    }
    let length = head
        .to_lowercase()
        .lines()
        .find_map(|l| {
            l.strip_prefix("content-length: ")
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0);
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or_default();
    let _ = write!(
        stream,
        "HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nLocation: http://127.0.0.1:1/leak\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        response.len(),
        response
    );
    (head, body)
}
fn model_input(body: &Value) -> Value {
    serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap()
}

fn fixture(id: usize) -> Profile {
    let mut p = Profile::preset(id);
    p.key = "fixture-key".into();
    p.model = "fixture-model".into();
    if p.url.is_empty() {
        p.url = "https://example.invalid/prefix/v1/".into()
    }
    p
}
fn chat(content: &str) -> Value {
    json!({"choices":[{"finish_reason":"stop","message":{"content":content}}],"usage":{"total_tokens":71}})
}
#[test]
fn contracts_both_directions() {
    let paths = [
        "",
        "/translate/v2/translate",
        "/v1/chat/completions",
        "/chat/completions",
        "/api/v1/chat/completions",
        "/v1beta/openai/chat/completions",
        "/openai/v1/chat/completions",
        "/prefix/v1/chat/completions",
        "/v1/chat/completions",
        "/v1/chat/completions",
        "/prefix/v1/chat/completions",
        "/v2/translate",
        "/v2/translate",
        "/language/translate/v2",
        "/prefix/v1/translate",
    ];
    for (id, path) in paths.iter().enumerate().skip(1) {
        for (pair, text, answer) in [("en-ru", "Hello", "Привет"), ("ru-en", "Привет", "Hello")]
        {
            let p = fixture(id);
            let value = match id {
                1 | 11 | 12 => json!({"translations":[{"text":answer}]}),
                13 => json!({"data":{"translations":[{"translatedText":answer}]}}),
                14 => json!({"translatedText":answer}),
                _ => chat(&json!({"translation":answer}).to_string()),
            };
            let (addr, task) = server(200, value.to_string());
            let reply = Client::new(addr).call(&p, pair, text, false);
            assert_eq!(reply.status, 2, "{id}");
            assert_eq!(reply.text, answer);
            let (h, b) = task.join().unwrap();
            if (2..=10).contains(&id) {
                assert_eq!(b["reasoning_effort"], "none");
                assert_eq!(b["stream"], false);
            } else {
                assert!(b.get("reasoning_effort").is_none());
            }
            assert!(h.starts_with(&format!("POST {path} HTTP/1.1")));
            assert!(!h.lines().next().unwrap().contains("fixture-key"));
            let (a, z) = pair.split_once('-').unwrap();
            let auth = match id {
                1 => "Authorization: Api-Key fixture-key",
                11 | 12 => "Authorization: DeepL-Auth-Key fixture-key",
                13 => "X-Goog-Api-Key: fixture-key",
                14 => "",
                _ => "Authorization: Bearer fixture-key",
            };
            assert!(h.to_lowercase().contains(&auth.to_lowercase()));
            match id {
                1 => {
                    assert_eq!(b["sourceLanguageCode"], a);
                    assert_eq!(b["targetLanguageCode"], z);
                    assert_eq!(b["texts"][0], text);
                    assert_eq!(b["folderId"], "fixture-model")
                }
                11 | 12 => {
                    assert_eq!(b["source_lang"], a.to_uppercase());
                    assert_eq!(b["target_lang"], z.to_uppercase());
                    assert_eq!(b["text"][0], text)
                }
                13 | 14 => {
                    assert_eq!(b["source"], a);
                    assert_eq!(b["target"], z);
                    assert_eq!(b["q"], text);
                    if id == 14 {
                        assert_eq!(b["api_key"], "fixture-key")
                    }
                }
                _ => {
                    assert_eq!(b["model"], "fixture-model");
                    assert_eq!(model_input(&b)["target"], text);
                    assert_eq!(b["messages"][1]["role"], "user");
                    assert_eq!(reply.tokens, 71);
                    assert_eq!(
                        b[if matches!(id, 2 | 10) {
                            "max_completion_tokens"
                        } else {
                            "max_tokens"
                        }],
                        LLM_TOKENS
                    );
                    {
                        let spec = &b["response_format"]["json_schema"];
                        assert_eq!(spec["strict"], true);
                        assert_eq!(spec["schema"]["additionalProperties"], false);
                        assert_eq!(spec["schema"]["required"], json!(["translation"]));
                    }
                }
            }
        }
        let (addr, task) = server(401, "{}".into());
        assert_eq!(
            Client::new(addr)
                .call(&fixture(id), "en-ru", "hello", false)
                .status,
            4
        );
        task.join().unwrap();
        println!("contract {id}: POST {path} x 2 + authentication error");
    }
}
#[test]
fn errors_and_no_redirects() {
    for (code, body, expected) in [
        (403, "{}", 6),
        (
            403,
            r#"{"error":{"code":"unsupported_country_region_territory"}}"#,
            5,
        ),
        (429, "{}", 9),
        (429, r#"{"error":{"code":"insufficient_quota"}}"#, 7),
        (400, "{}", 10),
        (404, "{}", 8),
        (500, "{}", 11),
        (307, "{}", 12),
        (200, "broken", 12),
        (200, &"x".repeat(65537), 12),
    ] {
        let (addr, task) = server(code, body.into());
        let r = Client::new(addr).call(&fixture(2), "en-ru", "Hello", false);
        assert_eq!(r.status, expected);
        assert!(r.text.is_empty());
        task.join().unwrap();
    }
}
#[test]
fn schema_is_closed_and_no_silent_retries() {
    let mut p = fixture(2);
    for content in [
        r#"{"translation":"ok","extra":1}"#,
        r#"{"translation":"ok","translation":"bad"}"#,
        "plain",
        r#"{"translation":null}"#,
    ] {
        assert!(decode(&p, &chat(content)).is_none());
    }
    let mut v = chat(r#"{"translation":"ok"}"#);
    v["choices"][0]["finish_reason"] = json!("length");
    assert!(decode(&p, &v).is_none());
    v["choices"][0]["finish_reason"] = json!("stop");
    v["choices"][0]["message"]["refusal"] = json!("no");
    assert!(decode(&p, &v).is_none());
    v["choices"][0]["message"]["refusal"] = json!("");
    v["choices"][0]["message"]["tool_calls"] = json!([]);
    assert_eq!(decode(&p, &v).as_deref(), Some("ok"));
    v["choices"][0]["message"]["tool_calls"] = json!([{"id":"call"}]);
    assert!(decode(&p, &v).is_none());
    p.format = 2;
    p.tokens = 32;
    let b = request(&p, "en-ru", "input", false, None).unwrap().body;
    assert!(b.get("response_format").is_none());
    assert_eq!(b["max_completion_tokens"], 32);
    assert_eq!(decode(&p, &chat("ok")).unwrap(), "ok");
    p.tokens = LLM_TOKENS + 1;
    assert!(!p.valid());
}
#[test]
fn probe_has_no_text_or_generation() {
    let (addr, task) = server(405, "".into());
    assert_eq!(
        Client::new(addr)
            .call(&fixture(5), "en-ru", "secret", true)
            .status,
        1
    );
    let (h, b) = task.join().unwrap();
    assert!(h.starts_with("GET /v1beta/openai/models "));
    assert!(b.is_null());
    assert!(!h.contains("secret"));
    let mut p = fixture(10);
    for bad in [
        "http://example.invalid",
        "https://user@example.invalid",
        "https://example.invalid/?key=xx",
        "file:///tmp",
    ] {
        p.url = bad.into();
        assert!(request(&p, "en-ru", "input", false, None).is_err())
    }
}
#[test]
fn model_picker_validates_ids() {
    let (addr, task) = server(
        200,
        json!({"data":[{"id":"small"},{"id":"small"},{"id":"red##injected"},{"id":"large"}]})
            .to_string(),
    );
    let r = Client::new(addr).call(&fixture(2), "en-ru", "", true);
    assert_eq!(r.models, ["large", "small"]);
    let (head, body) = task.join().unwrap();
    assert!(head.starts_with("GET /v1/models "));
    assert!(
        head.to_ascii_lowercase()
            .contains("cache-control: no-cache")
    );
    assert!(body.is_null());
}
#[test]
fn local_dns_tls_timeout_and_disconnect() {
    let mut client = Client::new("127.0.0.1:1".parse().unwrap());
    client.agent = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .resolver(|_: &str| Err(std::io::Error::other("fixture DNS failure")))
        .build();
    assert_eq!(client.call(&fixture(2), "en-ru", "", true).status, 13);
    for failure in ["timeout", "disconnect", "tls"] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = Client::new(listener.local_addr().unwrap());
        client.tls = failure == "tls";
        let task = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            if failure == "timeout" {
                std::thread::sleep(Duration::from_millis(3300));
            }
            if failure == "tls" {
                let _ = socket.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            }
        });
        let r = client.call(&fixture(2), "en-ru", "", true);
        assert_eq!(r.status, 13, "{failure}");
        if failure == "timeout" {
            assert!((2700..=4200).contains(&r.ms))
        }
        task.join().unwrap();
    }
}

#[test]
fn yandex_free_legacy_contract() {
    let p = Profile::preset(16);
    for (pair, text, answer) in [
        (
            "en-ru",
            "Where is the train station?",
            "Где находится железнодорожная станция?",
        ),
        (
            "ru-en",
            "Где находится вокзал?",
            "Where is the train station?",
        ),
    ] {
        let req = request(&p, pair, text, false, None).unwrap();
        let u = url::Url::parse(&req.url).unwrap();
        let q: std::collections::HashMap<_, _> = u.query_pairs().collect();
        assert_eq!(u.path(), "/api/v1/tr.json/translate");
        assert_eq!(q["srv"], "ios");
        assert_eq!(q["lang"], pair);
        assert_eq!(q["ucid"], "9676696D-0B56-4F13-B4D5-4A3DA2A3344D");
        assert_eq!(q["sid"], "1A5A10A952AB4A3B82533F44B87EE696");
        assert_eq!(q["id"], "1A5A10A952AB4A3B82533F44B87EE696-0-0");
        assert!(req.auth.is_none());
        assert_eq!(
            decode(&p, &json!({"code":200,"text":[answer]})).as_deref(),
            Some(answer)
        );
        assert!(decode(&p, &json!({"code":403,"text":[answer]})).is_none());
    }
    assert!(
        request(&p, "en-ru", "", true, None)
            .unwrap()
            .url
            .contains("/getLangs?")
    );
}

#[test]
fn availability_is_keyless_head_for_every_provider() {
    for id in (1..17).filter(|id| *id != 15) {
        let p = if id == 16 {
            Profile::preset(16)
        } else {
            fixture(id)
        };
        let (addr, task) = server(401, "".into());
        let reply = Client::new(addr).ping(&p);
        assert_eq!(reply.status, 1);
        assert!(reply.text.is_empty() && reply.tokens == 0);
        let (head, body) = task.join().unwrap();
        assert!(head.starts_with("HEAD / HTTP/1.1"));
        assert!(!head.to_lowercase().contains("authorization"));
        assert!(!head.contains("fixture-key"));
        assert!(body.is_null());
    }
}

#[test]
fn format_negotiation_is_persistent_and_scoped() {
    let dir = std::env::temp_dir().join(format!("samp-format-{}", std::process::id()));
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let task = std::thread::spawn(move || {
        let rejected = json!({"error":{"type":"invalid_request_error","param":"response_format","code":null,
            "message":"Invalid parameter: response_format of type json_schema is not supported with this model."}});
        let plain = chat("Hello");
        let object = chat(r#"{"translation":"Hello"}"#);
        for (code, response, expected) in [
            (400, &rejected, "json_schema"),
            (200, &object, "json_object"),
            (200, &object, "json_object"),
            (400, &rejected, "json_schema"),
            (
                422,
                &json!({"error":{"param":"response_format", "code":"unsupported_parameter"}}),
                "json_object",
            ),
            (200, &plain, ""),
            (200, &plain, ""),
            (200, &object, "json_schema"),
            (200, &object, "json_schema"),
        ] {
            let (_, body) = serve(&socket, code, &response.to_string());
            assert_eq!(
                body["response_format"]["type"].as_str().unwrap_or(""),
                expected
            );
        }
    });
    let mut p = fixture(10);
    for change in ["", "", "model", "", "key", "url"] {
        match change {
            "model" => p.model.push('2'),
            "key" => p.key.push('2'),
            "url" => p.url.push_str("other"),
            _ => {}
        }
        let mut client = Client::new(addr);
        client.format_dir = Some(dir.clone());
        assert_eq!(client.call(&p, "ru-en", "Привет", false).text, "Hello");
    }
    task.join().unwrap();
    let entries = std::fs::read_dir(&dir)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(entries.len(), 4);
    for entry in entries {
        assert_eq!(entry.file_name().len(), 64);
        assert_eq!(entry.metadata().unwrap().len(), 1);
        std::fs::remove_file(entry.path()).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn format_retries_require_explicit_rejection() {
    for (code, error) in [
        (401, json!({"message":"unsupported response_format"})),
        (429, json!({"message":"unsupported response_format"})),
        (
            400,
            json!({"message":"invalid schema for response_format: unsupported keyword"}),
        ),
        (
            400,
            json!({"param":"max_tokens","code":"unsupported_parameter"}),
        ),
        (400, json!({"message":"missing model"})),
        (
            422,
            json!({"param":"response_format","message":"malformed request"}),
        ),
    ] {
        assert!(!unsupported_format(code, &json!({"error":error})));
    }
}

#[test]
fn llm_large_dialog_and_native_font_keep_independent_limits() {
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(),
        probe: false, catalog: false, fallback: None, cpu: false,
    };
    let job = |surface, items| Batch { example:None,
        retry: PartialRows::new(), categories: vec![], dictionary: vec![],
        command: None,
        id: 1, surface, items, fields: vec![], context: vec![],
    };
    let long = "Мужчина в тёмной куртке. ".repeat(40);
    assert!(long.len() > FIELD_BYTES);
    assert!(!valid_online_text("Descripción", &long));
    let content = json!({"translations":[
        {"id":0, "translation":"Описание"}, {"id":1, "translation":long},
    ]});
    let (addr, dialog) = server(200, chat(&content.to_string()).to_string());
    let reply = batch::translate(&Client::new(addr), &route,
        job(2, vec!["Descripción".into(), "Un hombre con chaqueta oscura. ".repeat(40)]));
    assert_eq!(reply.replies[1].text, long);
    let (_, body) = dialog.join().unwrap();
    assert_eq!(body["max_completion_tokens"], LLM_TOKENS);
    assert!(model_input(&body)["context"].get("font").is_none());

    let (addr, hud) = server(200, chat(r#"{"translation":"Больница"}"#).to_string());
    let reply = batch::translate(&Client::new(addr), &route, job(16, vec!["Hospital".into()]));
    assert_eq!(reply.replies[0].text, "Больница");
    let (_, body) = hud.join().unwrap();
    let input = model_input(&body);
    assert_eq!(input["target"], "Hospital");
    assert!(input["context"]["font"].as_str().unwrap().contains("ASCII"));
    let font = input["context"]["font"].as_str().unwrap();
    assert!(font.contains("Unicode"));
    assert!(!font.contains("only"));
    assert!(body["messages"][0]["content"].as_str().unwrap().contains("Spanish user interface text into Russian"));

    // Reject excess target bytes before contacting a provider.
    let oversized = job(2, vec!["x".repeat(LLM_INPUT_BYTES), "y".into()]);
    let denied = batch::translate(&Client::new(addr), &route, oversized);
    assert_eq!(denied.replies.len(), 2);
    assert!(denied.replies.iter().all(|r| r.status == 12 && r.text.is_empty()));
}

#[test]
fn llm_batch_returns_valid_ids_without_waiting_for_a_retry() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let task = std::thread::spawn(move || {
        let response = chat(
            r#"{"translations":[[2,"Three"],[0,"One"]]}"#,
        );
        let (_, body) = serve(&socket, 200, &response.to_string());
        assert_eq!(body["stream"], true);
        assert!(
            body["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains(TEXT_RULES)
        );
        assert_eq!(body["reasoning_effort"], "none");
        assert_eq!(body["max_completion_tokens"], LLM_TOKENS);
        let schema = &body["response_format"]["json_schema"]["schema"];
        assert_eq!(
            schema["properties"]["translations"]["items"]["type"],
            "array"
        );
        let input: Value =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(input["target"][1], json!({"id":1,"text":"Два"}));
    });
    let mut profile = fixture(2);
    profile.model = "gpt-5.4-mini".into();
    let route = Route {
        profile,
        pair: "ru-en".into(),
        probe: false,
        catalog: false,
        fallback: None,
        cpu: false,
    };
    let batch = Batch { example:None,
        retry: PartialRows::new(), categories: vec![], dictionary: vec![],
        command: None,
        id: 57, surface: 1, context: vec![],
        fields: vec![],
        items: vec!["Один".into(), "Два".into(), "Три".into()],
    };
    let result = batch::translate(&Client::new(addr), &route, batch);
    assert_eq!(result.id, 57);
    assert_eq!(
        result
            .replies
            .iter()
            .map(|r| r.text.as_str())
            .collect::<Vec<_>>(),
        ["One", "", "Three"]
    );
    assert_eq!(
        result.replies.iter().map(|r| r.status).collect::<Vec<_>>(),
        [2, 12, 2]
    );
    assert_eq!(result.replies.iter().map(|r| r.tokens).sum::<u64>(), 71);
    task.join().unwrap();
}

#[test]
fn llm_batch_isolates_bad_rows_and_preserves_inline_units() {
    assert!(valid_online_text("Always open", "Открыто 24/7"));
    assert!(valid_online_text("Half", "1/2"));
    assert!(!valid_online_text("Hello", "1/pay"));
    let rows = batch::parse(
        r#"{"translations":[
        {"id":5,"translation":"Скорость в км/ч"},
        {"id":0,"translation":"safe"},
        {"id":1,"translation":"say /pay"},
        {"id":2,"translation":"duplicate"},
        {"id":2,"translation":"different"},
        {"id":2,"translation":"third"},
        {"id":3,"translation":null},
        {"id":4,"translation":"extra","extra":true},
        {"id":12,"translation":"unknown"},
        null
    ]}"#,
        &vec!["source".to_owned(); 6],
    )
    .unwrap();
    assert_eq!(
        rows,
        [
            Some("safe".into()),
            None,
            None,
            None,
            None,
            Some("Скорость в км/ч".into())
        ]
    );
    for bad in [
        "/pay",
        " /cmd",
        "a//b",
        "abc/",
        "a /b",
        "a:/b",
        "{abcdef}x",
        "a\nb",
    ] {
        assert!(!valid_online_text("source", bad));
    }
    let (addr, task) = server(200, chat(r#"{"translation":"км/ч"}"#).to_string());
    let reply = Client::new(addr).call(&fixture(2), "en-ru", "kmh", false);
    assert_eq!(reply.text, "км/ч");
    task.join().unwrap();
}

#[test]
fn online_labels_must_match_their_own_source() {
    let input = "Press {E} then {ALT}";
    let output = "Нажмите {E}, затем {ALT}";
    assert!(valid_online_text(input, output));
    for changed in [
        "Нажмите {ALT}, затем {E}",
        "{E} {E} {ALT}",
        "{E} {alt}",
        "{E}",
        "{E} {ALT} {ffffff}",
        "{E} {ALT}}",
        "Нажмите клавиши",
    ] {
        assert!(!valid_online_text(input, changed));
    }
    for unsafe_input in ["{FFFFFF}", "{ffaabbcc}", "{/me}", "{a{b}}", "{}", "{ALT"] {
        assert!(!valid_online_text(unsafe_input, unsafe_input));
    }
    let rows = batch::parse(
        r#"{"translations":[{"id":1,"translation":"{E}"},{"id":0,"translation":"{E}"}]}"#,
        &["{E}".into(), "{ALT}".into()],
    )
    .unwrap();
    assert_eq!(rows, [Some("{E}".into()), None]);
    let (addr, task) = server(
        200,
        chat(&json!({"translation":output}).to_string()).to_string(),
    );
    let reply = Client::new(addr).call(&fixture(2), "en-ru", input, false);
    assert_eq!(reply.text, output);
    let (_, body) = task.join().unwrap();
    assert!(
        body["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(TEXT_RULES)
    );
}

#[test]
fn llm_batches_reject_bad_ids_and_unsafe_output() {
    assert!(PARALLEL >= 3);
    assert_eq!(BATCH_SIZE, 256);
    for content in [
        r#"{"translations":[]}"#,
        r#"{"translations":[{"id":0,"translation":"Hello"},{"id":0,"translation":"Again"}]}"#,
        r#"{"translations":[{"id":2,"translation":"Unexpected"}]}"#,
        r#"{"translations":[{"id":1,"translation":"/command"}]}"#,
        r#"{"translations":[{"id":1,"translation":"Hello","other":true}]}"#,
    ] {
        assert!(batch::parse(content, &["first".into(), "second".into()]).is_none());
    }
}

#[test]
fn styled_document_requires_source_links_and_preserves_valid_siblings() {
    let items = vec!["\x1ePorta \x1fazul".into(), "Sair".into()];
    let parse = |index: usize| {
        batch::parse(&json!({"translations":[
            {"id":1,"translation":[{"source":0,"text":"Exit"}]},
            {"id":0,"translation":[{"source":index,"text":"Blue "},{"source":0,"text":"door"}]}
        ]}).to_string(), &items).unwrap()
    };
    assert_eq!(parse(1), [Some("1:Blue \x1f0:door".into()), Some("Exit".into())]);
    assert_eq!(parse(2), [None, Some("Exit".into())]);
}

#[test]
fn effort_fallback_is_shared_persistent_and_independent_of_format() {
    let dir = std::env::temp_dir().join(format!("samp-effort-{}", std::process::id()));
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let task = std::thread::spawn(move || {
        let no_schema = json!({"error":{"param":"response_format","code":"unsupported_value"}});
        let no_effort = json!({"error":{"param":"reasoning_effort","code":"unsupported_value"}});
        let success = chat(r#"{"translation":"Hello"}"#);
        for (code, response, effort, format) in [
            (400, &no_schema, true, "json_schema"),
            (400, &no_effort, true, "json_object"),
            (200, &success, false, "json_object"),
            (200, &success, false, "json_object"),
            (200, &success, false, "json_object"),
            (200, &success, true, "json_schema"),
        ] {
            let (_, body) = serve(&socket, code, &response.to_string());
            assert_eq!(body["response_format"]["type"], format);
            assert_eq!(
                body.get("reasoning_effort").cloned(),
                effort.then(|| json!("none"))
            );
            assert_eq!(model_input(&body)["target"], "Привет");
            assert_eq!(body["stream"], false);
        }
    });
    let mut p = fixture(10);
    let mut client = Client::new(addr);
    client.format_dir = Some(dir.clone());
    let mut parallel = client.clone();
    parallel.format_dir = None;
    assert_eq!(client.call(&p, "ru-en", "Привет", false).text, "Hello");
    assert_eq!(parallel.call(&p, "ru-en", "Привет", false).text, "Hello");
    let mut restarted = Client::new(addr);
    restarted.format_dir = Some(dir.clone());
    assert_eq!(restarted.call(&p, "ru-en", "Привет", false).text, "Hello");
    std::fs::remove_file(dir.join(format_id(&p))).unwrap();
    std::fs::remove_dir(dir).unwrap();
    p.model.push('2');
    assert_eq!(parallel.call(&p, "ru-en", "Привет", false).text, "Hello");
    task.join().unwrap();
}

#[test]
fn effort_fallback_preserves_batch_and_stops_after_one_retry() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let task = std::thread::spawn(move || {
        let rejection =
            json!({"detail":[{"loc":["body","reasoning_effort"],"type":"literal_error"}]})
                .to_string();
        let (_, mut first) = serve(&socket, 422, &rejection);
        let (_, second) = serve(&socket, 422, &rejection);
        assert_eq!(
            first.as_object_mut().unwrap().remove("reasoning_effort"),
            Some(json!("none"))
        );
        assert_eq!(first, second);
        let (_, third) = serve(
            &socket,
            200,
            &chat(r#"{"translation":"Hello"}"#).to_string(),
        );
        assert_eq!(third["reasoning_effort"], "none");
        assert_eq!(model_input(&third)["target"], "Привет");
    });
    let p = fixture(3);
    let client = Client::new(addr);
    assert_eq!(
        client
            .complete(
                &p,
                "ru-en",
                r#"[{"id":0,"text":"Раз"},{"id":1,"text":"Два"}]"#,
                false,
                &["Раз".into(), "Два".into()], Prompt::default()
            )
            .status,
        10
    );
    assert_eq!(client.call(&p, "ru-en", "Привет", false).text, "Hello");
    task.join().unwrap();
}

#[test]
fn effort_retries_require_explicit_rejection() {
    let named = json!({"error":{"message":"Unsupported value: 'reasoning_effort' does not support 'none' with this model."}});
    assert!(unsupported_effort(400, &named));
    assert!(unsupported_effort(
        400,
        &json!({"error":{"param":"reasoning_effort","code":"unsupported_parameter"}})
    ));
    assert!(unsupported_effort(
        422,
        &json!({"detail":[{"loc":["body","reasoning_effort"],"type":"extra_forbidden"}]})
    ));
    for code in [401, 403, 429, 500] {
        assert!(!unsupported_effort(code, &named));
    }
    for response in [
        json!({"error":{"message":"invalid request"}}),
        json!({"error":{"param":"reasoning_effort","message":"malformed request"}}),
        json!({"error":{"param":"response_format","message":"unsupported with reasoning_effort"}}),
        json!({"error":{"param":"max_tokens","code":"unsupported_parameter"}}),
    ] {
        assert!(!unsupported_effort(400, &response));
    }
}

#[test]
fn positional_batches_require_complete_arrays_and_validate_each_field() {
    for id in [1, 11, 12, 13, 14] {
        let body = match id {
            13 => json!({"data":{"translations":[{"translatedText":"door"},{"translatedText":"/command"}]}}),
            14 => json!({"translatedText":["door","/command"]}),
            _ => json!({"translations":[{"text":"door"},{"text":"/command"}]}),
        };
        assert!(group_limit(id) >= 2);
        assert!(batch::positional(id, &body, 3).is_none());
        let (addr, received) = server(200, body.to_string());
        let route = Route {
            profile: fixture(id), pair: "pt-en".into(), fallback: None,
            cpu: false, probe: false, catalog: false,
        };
        let request = Batch { example:None, retry: PartialRows::new(), categories: vec![], dictionary: vec![], command: None, id: 33, surface: 0, context: vec![], items: vec!["porta".into(),"rua".into()], fields: vec![] };
        let result = batch::translate(&Client::new(addr), &route, request);
        let (_, payload) = received.join().unwrap();
        assert_eq!(payload[array_field(id).unwrap()], json!(["porta","rua"]));
        assert_eq!(result.replies[0].text, "door");
        assert_eq!(result.replies[1].status, 12);
    }
}

#[test]
fn single_field_context_is_identical_and_excluded_from_label_validation() {
    let title = Field { document: 0, role: Role::Title, row: 0, column: 0 };
    let cell = Field { role: Role::Cell, ..title };
    let mut requests = Vec::new();
    for id in [2, 10] {
        let (addr, received) = server(200, chat(r#"{"translation":"Open"}"#).to_string());
        let route = Route {
            profile: fixture(id), pair: "pt-en".into(), fallback: None,
            probe: false, catalog: false, cpu: false,
        };
        let batch = Batch { example:None,
            retry: PartialRows::new(), categories: vec![], dictionary: vec![],
            command: None,
            id: 1, surface: 2, items: vec!["Abrir".into()], fields: vec![Some(cell)],
            context: vec![Reference { field: Some(title), text: "Porta {E}".into(), prefix: None }],
        };
        let result = batch::translate(&Client::new(addr), &route, batch);
        assert_eq!(result.replies[0].text, "Open");
        let (_, body) = received.join().unwrap();
        assert_eq!(model_input(&body), json!({
            "context":{"surface":"dialog","field":cell,
                "references":[{"field":title,"text":"Porta {E}"}]},
            "target":"Abrir"
        }));
        requests.push(body);
    }
    assert_eq!(requests[0], requests[1]);
}

#[test]
fn compatible_uses_the_same_contract_and_format_cache_as_openai() {
    let openai = fixture(2);
    let mut compatible = fixture(10);
    compatible.url = openai.url.clone();
    assert_eq!(format_id(&openai), format_id(&compatible));
    for probe in [true, false] {
        let a = request(&openai, "en-ru", "Hello", probe, None).unwrap();
        let b = request(&compatible, "en-ru", "Hello", probe, None).unwrap();
        assert_eq!((a.url, a.auth, a.body), (b.url, b.auth, b.body));
    }
}

#[test]
fn model_input_omits_empty_properties_without_changing_indices_or_runs() {
    let input = encode_input(
        json!({"surface":"incoming chat","extra": {"empty": null}, "unused": [],
            "references":[{"field":null, "prefix":"  ", "text":"hello"},
                          {"prefix":"Kim", "text":"hi"}]}),
        json!([{"id":0, "runs":[" ", "text"], "field":null, "flag":false}]),
    );
    assert_eq!(serde_json::from_str::<Value>(&input).unwrap(), json!({
        "context":{"surface":"incoming chat","references":[{"text":"hello"},{"prefix":"Kim","text":"hi"}]},
        "target":[{"id":0, "runs":[" ", "text"], "flag":false}]
    }));
}

#[test]
fn chat_style_is_scoped_to_the_players_own_messages() {
    let route = Route {
        profile: fixture(2), pair: "ru-en".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    for surface in [1, 2, 64, 128] {
        let (addr, task) = server(200, chat(r#"{"translation":"like mine"}"#).to_string());
        let job = Batch { example:None,
            retry: PartialRows::new(), categories: vec![], dictionary: vec![], id: 8, surface, items: vec!["как у мя".into()],
            fields: vec![], context: vec![], command: None,
        };
        assert_eq!(batch::translate(&Client::new(addr), &route, job).replies[0].status, 2);
        let (_, body) = task.join().unwrap();
        let system = body["messages"][0]["content"].as_str().unwrap();
        assert_eq!(system.contains(PLAYER_VOICE), matches!(surface, 64 | 128));
        assert_eq!(model_input(&body)["target"], "как у мя");
    }
}

#[test]
fn command_translation_gets_the_remaining_wire_budget() {
    let (addr, task) = server(200, chat(r#"{"translation":"Hola"}"#).to_string());
    let route = Route {
        profile: fixture(2), pair: "en-es".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let job = Batch { example:None,
        retry: PartialRows::new(), categories: vec![], dictionary: vec![],
        id: 8, surface: 64, items: vec!["Hello".into()], fields: vec![], context: vec![],
        command: Some(CommandBudget { bytes: 125, page: 1252, compact: true }),
    };
    assert_eq!(batch::translate(&Client::new(addr), &route, job).replies[0].text, "Hola");
    let (_, body) = task.join().unwrap();
    assert!(body["messages"][0]["content"].as_str().unwrap().contains("125 bytes"));
    assert!(body["messages"][0]["content"].as_str().unwrap().contains(PLAYER_VOICE));
    assert_eq!(model_input(&body)["context"]["output_budget"]["previous_translation_too_long"], true);
}

#[test]
fn rejected_output_budget_uses_provider_default_and_remembers_it() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = Client::new(socket.local_addr().unwrap());
    let task = std::thread::spawn(move || {
        let (_, initial) = serve(&socket, 400, r#"{"error":{"param":"max_completion_tokens"}}"#);
        assert_eq!(initial["max_completion_tokens"], 16384);
        for _ in 0..2 {
            let (_, body) = serve(&socket, 200, &chat(r#"{"translation":"Hola"}"#).to_string());
            assert!(body.get("max_completion_tokens").is_none());
            assert_eq!(body["response_format"]["type"], "json_schema");
        }
    });
    for _ in 0..2 {
        assert_eq!(client.call(&fixture(2), "en-es", "Hello", false).text, "Hola");
    }
    task.join().unwrap();
}

#[test]
fn incoming_stream_rejection_is_learned_and_does_not_hold_chat_for_vocabulary() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = socket.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (_, first) = serve(&socket, 400, r#"{"error":{"param":"stream_options"}}"#);
        assert_eq!(first["stream_options"]["include_usage"], true);
        let (_, second) = serve(&socket, 422, r#"{"error":{"param":"stream"}}"#);
        assert_eq!(second["stream"], true);
        assert!(second.get("stream_options").is_none());
        for _ in 0..2 {
            let (_, body) = serve(&socket, 200, &chat(r#"{"translations":[[0,"Vehicles:"]]}"#).to_string());
            assert_eq!(body["stream"], false);
            assert!(model_input(&body)["context"].get("dictionary").is_none());
            assert!(model_input(&body)["context"].get("categories").is_none());
            assert_eq!(body["response_format"]["json_schema"]["schema"]["required"], json!(["translations"]));
        }
    });
    let route = Route {
        profile: fixture(2), pair: "es-en".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let client = Client::new(addr);
    for id in 1..=2 {
        let result = batch::translate(&client, &route, Batch { example:None,
            id, surface: 1, items: vec!["Coches: /motor".into()], retry: PartialRows::new(), categories: vec!["Transport".into()], dictionary: vec!["/motor".into()],
            command: None, fields: vec![], context: vec![],
        });
        assert_eq!(result.replies[0].text, "Vehicles: /motor");
        assert!(result.commands.is_empty());
    }
    server.join().unwrap();
}

#[test]
fn sse_publishes_only_complete_valid_rows_across_utf8_and_json_boundaries() {
    let text = json!({"translations":[
        [2, "Цена [2] \"тест\" \\ путь 🛻"], [0,"bad /command"],
        [1,[{"source":1,"text":"Дверь "},{"source":0,"text":"синяя"}]],
        [2,"duplicate"]
    ], "vocabulary":{"commands":{"/test":"example"}}}).to_string();
    let mut wire = String::from(": keep-alive\r\n\r\n");
    for ch in text.chars() {
        let frame = json!({"choices":[{"delta":{"content":ch.to_string()}}]});
        wire.push_str(&format!("data: {frame}\r\n\r\n"));
    }
    wire.push_str("data: {\"choices\":[{\"finish_reason\":\"stop\",\"delta\":{}}]}\n\n");
    wire.push_str("data: {\"choices\":[],\"usage\":{\"total_tokens\":87}}\n\ndata: [DONE]\n\n");
    let inputs = ["no command", "\x1eBlue \x1fdoor", "price"].map(str::to_owned);
    let early = std::cell::RefCell::new(Vec::new());
    let output = batch::stream::read(wire.as_bytes(), &inputs, &|i, s| early.borrow_mut().push((i,s))).unwrap();
    assert_eq!(early.into_inner(), [(2, "Цена [2] \"тест\" \\ путь 🛻".into()), (1,"1:Дверь \x1f0:синяя".into())]);
    assert_eq!(output["usage"]["total_tokens"], 87);
    let rows = batch::parse(batch::content(&output).unwrap(), &inputs).unwrap();
    assert_eq!(rows, [None, Some("1:Дверь \x1f0:синяя".into()), None]);
    let raw = "data: {\"choices\":[{\"delta\":{\"content\":\"{\\\"translations\\\":[[0,\\\"half\"}}]}\n\n";
    assert_eq!(batch::stream::read(raw.as_bytes(), &inputs, &|_, _| panic!()), Err(13));
    for field in [json!({"refusal":"No"}), json!({"tool_calls":[{}]})] {
        let frame = json!({"choices":[{"delta":field}]});
        let wire = format!("data: {frame}\n\n");
        assert_eq!(batch::stream::read(wire.as_bytes(), &inputs, &|_, _| panic!()), Err(12));
    }
}

#[test]
fn keyed_stream_checks_each_completed_string_or_run_list_and_rejects_duplicate_keys() {
    let response = r#"{"translations": {"2": "Цена: \"10\" 🛻","1":[{"source":1,"text":"Дверь "},{"source":0,"text":"синяя"}],"0":"Лишняя /cmd","3":"да", "3":"нет", "04":"неверный ключ"},"vocabulary":{"commands":{"/test":"example"}}}"#;
    let mut wire = String::new();
    for ch in response.chars() {
        let frame = json!({"choices":[{"delta":{"content":ch.to_string()}}]});
        wire.push_str(&format!("data: {frame}\n\n"));
    }
    wire.push_str("data: {\"choices\":[{\"finish_reason\":\"stop\",\"delta\":{}}]}\n\ndata: [DONE]\n\n");
    let inputs = ["no command", "\x1eBlue \x1fdoor", "price", "yes", "key"].map(str::to_owned);
    let early = std::cell::RefCell::new(Vec::new());
    let output = batch::stream::read(wire.as_bytes(), &inputs, &|i,s| early.borrow_mut().push((i,s))).unwrap();
    assert_eq!(early.into_inner(), [(2, "Цена: \"10\" 🛻".into()), (1,"1:Дверь \x1f0:синяя".into()), (3,"да".into())]);
    let rows = batch::parse(batch::content(&output).unwrap(), &inputs).unwrap();
    assert_eq!(rows, [None, Some("1:Дверь \x1f0:синяя".into()), Some("Цена: \"10\" 🛻".into()), None, None]);
}

#[test]
fn command_prose_uses_plain_required_keys_and_retries_without_commands_or_references() {
    let items = ["\x1eWelcome \x1fSam Lee", "Use /a or /b"].map(str::to_owned);
    let route = Route {
        profile: fixture(2), pair: "en-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    for retry in [false, true] {
        let response = if retry {
            json!({"translations":[[0,"Введи"],[1,"или"]]})
        } else {
            json!({"translations":{"0":[{"source":0,"text":"Привет, "},{"source":1,"text":"Sam Lee"}],"1":"Введи /а"}})
        };
        let (addr, received) = server(200, chat(&response.to_string()).to_string());
        let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
            id: 47, retry: if retry { [(0, vec![])].into() } else { PartialRows::new() }, categories: vec![], dictionary: vec![], command: None, surface: 1,
            fields: vec![], context: vec![Reference { text: "See /help".into(), ..Default::default() }],
            items: items[usize::from(retry)..].to_vec(),
        });
        let (_, body) = received.join().unwrap();
        let input = model_input(&body);
        let schema = &body["response_format"]["json_schema"]["schema"]["properties"]["translations"];
        if retry {
            assert_eq!(schema["type"], "object");
            assert_eq!(input, json!({"target":{"0":"Use","1":"or"}}));
            assert_eq!(result.replies[0].text, "Введи /a или /b");
        } else {
            assert_eq!(input["context"]["originals"][0]["text"], items[1]);
            assert_eq!(schema["required"], json!(["0","1","2"]));
            assert_eq!(schema["properties"]["0"]["type"], "array");
            for id in ["1", "2"] { assert_eq!(schema["properties"][id]["type"], "string"); }
            assert_eq!(result.replies[0].text, "0:Привет, \x1f1:Sam Lee");
            assert_eq!(result.replies[1].status, 12);
            let stats = result.fields.unwrap();
            assert_eq!((stats.missing, stats.invalid, stats.commands), (1, 1, 1));
        }
    }
}

#[test]
fn command_only_rows_need_no_translation_and_remain_dictionary_context() {
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let job = |dictionary| Batch { example:None,
        id: 48, retry: PartialRows::new(), categories: vec![], dictionary, command: None, surface: 1,
        fields: vec![], context: vec![], items: vec!["/a /b".into(), "\x1e/Mo\x1ftor /b".into()],
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = Client::new(listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let result = batch::translate(&client, &route, job(vec![]));
    assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(result.replies[0].text, "/a /b");
    assert_eq!(result.replies[1].text, "0:/Mo\x1f1:tor /b");
    let (addr, received) = server(200, chat(r#"{"category":"Авто","commands":{"/Motor":{"basis":"listed","action":"Завести двигатель"}}}"#).to_string());
    let result = batch::translate(&Client::new(addr), &route, job(vec!["/Motor".into()]));
    let (_, body) = received.join().unwrap();
    let input = model_input(&body);
    assert_eq!(input["context"]["originals"][1]["text"], "/Motor /b");
    assert!(input.get("target").is_none());
    assert_eq!(body["response_format"]["json_schema"]["schema"]["required"], json!(["category","commands"]));
    assert_eq!(result.commands[0], ["/Motor","Авто","Завести двигатель"]);
    assert_eq!(result.replies[1].text, "0:/Mo\x1f1:tor /b");
}

#[test]
fn all_incoming_display_routes_can_stream_their_translation_before_the_dictionary() {
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    for surface in [1, 2, 4, 8, 16, 32, 256] {
        let response = json!({
            "translations":{"0":"Введи","1":"для получения лицензии."},
            "vocabulary":{"category":"Документы","commands":{"/adquirirlicencia":{"basis":"instructed","action":"Получить лицензию"}}}
        });
        let (addr, request) = server(200, chat(&response.to_string()).to_string());
        let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
            id: 50, surface, retry: PartialRows::new(), command: None, fields: vec![], context: vec![],
            items: vec!["Usa /adquirirlicencia para obtener la licencia.".into()],
            categories: vec!["Документы".into()], dictionary: vec!["/adquirirlicencia".into()],
        });
        let (_, body) = request.join().unwrap();
        assert_eq!(body["stream"], true);
        assert_eq!(model_input(&body)["context"]["dictionary"], json!(["/adquirirlicencia"]));
        assert_eq!(result.replies[0].text, "Введи /adquirirlicencia для получения лицензии.");
        assert_eq!(result.commands[0], ["/adquirirlicencia","Документы","Получить лицензию"]);
    }
}

#[test]
fn command_dictionary_uses_the_translation_request() {
    let response = chat(r#"{
        "translations":{"0":"Transport help","1":"Cars:"},
        "vocabulary":{"category":"Transport",
        "commands":{"/motor":{"basis":"listed","action":"Start engine"},"/llenar":{"basis":"listed","action":"Refuel"},
                    "/luces":{"basis":"listed","action":["Other","Overwrite"]},"/fake":{"basis":"listed","action":["Spam","Extra"]}}}
    }"#);
    let (addr, received) = server(200, response.to_string());
    let route = Route { profile: fixture(2), pair: "es-en".into(), probe: false, catalog: false, fallback: None, cpu: false };
    let job = Batch { example:None, id: 42, retry: PartialRows::new(), categories: vec!["Money".into(),"Transport".into()], dictionary: vec!["/llenar".into(),"/motor".into()], command: None, surface: 1,
        fields: vec![], context: vec![], items: vec!["Ayuda de transporte".into(),"Coches: /llenar /motor /luces".into()] };
    let result = batch::translate(&Client::new(addr), &route, job);
    assert_eq!(result.replies[1].text, "Cars: /llenar /motor /luces");
    assert_eq!(result.commands.len(), 2);
    assert_eq!(result.commands[0], ["/llenar", "Transport", "Refuel"]);
    assert_eq!(result.commands[1], ["/motor", "Transport", "Start engine"]);
    let (_, body) = received.join().unwrap();
    let commands = &body["response_format"]["json_schema"]["schema"]["properties"]["vocabulary"]["properties"]["commands"];
    let action = &body["response_format"]["json_schema"]["schema"]["$defs"]["action"];
    assert_eq!(action["anyOf"][0]["type"], "null");
    let supported = &action["anyOf"][1];
    assert_eq!(supported["required"], json!(["basis","action"]));
    assert_eq!(supported["properties"]["basis"]["enum"], json!(["listed","instructed","explained"]));
    assert_eq!(commands["type"], "object");
    assert_eq!(commands["required"], json!(["/llenar","/motor"]));
    assert_eq!(commands["properties"].as_object().unwrap().len(), 2);
    assert_eq!(model_input(&body)["context"]["dictionary"], commands["required"]);
    assert_eq!(model_input(&body)["context"]["categories"], json!(["Money","Transport"]));
    let data = model_input(&body);
    assert_eq!(data["target"], json!({"0":"Ayuda de transporte","1":"Coches:"}));
    assert_eq!(data["context"]["originals"], json!([{"keys":[1],"text":"Coches: /llenar /motor /luces"}]));
    assert!(body["messages"][0]["content"].as_str().unwrap().contains("without arguments"));
}

#[test]
fn rejected_chat_commands_do_not_discard_dictionary_actions() {
    let response = chat(r#"{"translations":[[0,"Авто: /заправить"],[1,"Авто: /завести"]],
        "category":"Транспорт","commands":{"/llenar":{"basis":"explained","action":"Заправить"},"/motor":{"basis":"listed","action":"Завести двигатель"}}}"#);
    let (addr, received) = server(200, response.to_string());
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
        id: 45, retry: PartialRows::new(), categories: vec![], dictionary: vec!["/llenar".into(), "/motor".into()], command: None, surface: 1,
        fields: vec![], context: vec![], items: vec!["Autos: /llenar".into(), "Autos: /motor".into()],
    });
    let (_, body) = received.join().unwrap();
    let prompt = body["messages"][0]["content"].as_str().unwrap();
    assert!(prompt.contains("Never output slash commands in translations"));
    assert!(!prompt.contains("Copy every command"));
    assert_eq!(result.commands.len(), 2);
    assert!(result.replies.iter().all(|row| row.status == 12 && row.text.is_empty()));
}

#[test]
fn command_dictionary_only_batches_rows_without_requesting_translations() {
    let response = chat(r#"{"category":"Transport","commands":{
        "/llenar":{"basis":"listed","action":"Refuel"},"/motor":{"basis":"listed","action":"Start engine"},
        "/pay":{"basis":"explained","action":["Money","Give money"]},"/unknown":{"basis":"unclear","action":"Unknown command"}
    }}"#);
    let (addr, received) = server(200, response.to_string());
    let route = Route {
        profile: fixture(2), pair: "es-en".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let items = vec!["Transporte: /llenar".to_string(), "/motor".to_string(), "/pay /unknown".into()];
    let job = Batch { example:None,
        id: 43, retry: PartialRows::new(), categories: vec!["Money".into(),"Transport".into()], dictionary: vec!["/llenar".into(),"/motor".into(),"/pay".into(),"/unknown".into()], command: None, surface: 512,
        fields: vec![], context: vec![], items: items.clone(),
    };
    let result = batch::translate(&Client::new(addr), &route, job);
    assert_eq!(result.commands.len(), 4);
    assert_eq!(result.commands[1], ["/motor", "Transport", "Start engine"]);
    assert_eq!(result.commands[2], ["/pay", "Money", "Give money"]);
    assert_eq!(result.commands[3], ["/unknown", "", ""]);
    assert_eq!(result.replies.len(), items.len());
    for (reply, original) in result.replies.iter().zip(&items) {
        assert_eq!(reply.status, 2);
        assert_eq!(&reply.text, original);
    }
    let (_, body) = received.join().unwrap();
    let schema = &body["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["required"], json!(["category","commands"]));
    assert!(schema["properties"].get("translations").is_none());
    let input = model_input(&body);
    assert_eq!(input["context"]["categories"], json!(["Money","Transport"]));
    assert_eq!(input["target"][0]["text"], items[0]);
    assert_eq!(input["target"][1]["text"], items[1]);
    let prompt = body["messages"][0]["content"].as_str().unwrap();
    assert!(prompt.contains("without arguments") && !prompt.contains("translations"));
    assert!(prompt.contains("context.categories") && prompt.contains("Capitalize the first letter"));
}

#[test]
fn document_owns_commands_even_when_the_model_only_translates_prose() {
    let items = [
        "  [Autos]: /llaves   /motor /(a)(b)luz /llaves  ",
        "\x1eUsa \x1f/mo\x1ftor\x1f para arrancar.",
        "Usa /a o /b",
        "Usa /a o /b",
        "Usa /a o /b",
        "Usa /a o /b",
    ].map(str::to_owned);
    let (addr, request) = server(200, chat(&json!({"translations":[
        [0, "[Авто]:"], [1, "Используй"], [2, "чтобы завести."],
        [3, "Введи"], [4, "или"], [5, "Введи"],
        [7, "Введи /левую"], [8, "или"], [9, "Введи"], [10, "или"], [10, "ещё"],
    ]}).to_string()).to_string());
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
        id: 45, retry: PartialRows::new(), categories: vec![], dictionary: vec![], command: None, surface: 1, fields: vec![],
        context: vec![], items: items.to_vec(),
    });
    let (_, body) = request.join().unwrap();
    let data = model_input(&body);
    assert_eq!(data["context"]["originals"][1], json!({"keys":[1,2],"text":"Usa /motor para arrancar."}));
    assert_eq!(data["target"]["1"], "Usa");
    assert_eq!(data["target"]["2"], "para arrancar.");
    let stats = result.fields.as_ref().unwrap();
    assert!(stats.parsed && stats.keyed);
    assert_eq!((stats.expected, stats.missing, stats.invalid, stats.duplicate), (11, 1, 1, 1));
    assert_eq!(stats.commands, 1);
    assert_eq!(result.replies[3].partial, [Some("Введи".into()), None]);
    assert_eq!(result.replies[4].partial, [None, Some("или".into())]);
    assert_eq!(result.replies[5].partial, [Some("Введи".into()), None]);
    let rows: Vec<_> = result.replies.into_iter().map(|r| (r.status == 2).then_some(r.text)).collect();
    assert_eq!(rows[0].as_deref(), Some("  [Авто]: /llaves   /motor /(a)(b)luz /llaves  "));
    assert_eq!(rows[1].as_deref(), Some("0:Используй \x1f1:/mo\x1f2:tor\x1f3: чтобы завести."));
    assert_eq!(rows[2].as_deref(), Some("Введи /a или /b"));
    assert_eq!(&rows[3..], &[None, None, None]);
}

#[test]
fn rejected_prose_never_enters_a_retry_or_the_published_row() {
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let run = |retry, response: &str| {
        let (addr, request) = server(200, chat(response).to_string());
        let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
            id: 49, retry, categories: vec![], dictionary: vec![], command: None, surface: 1,
            fields: vec![], context: vec![], items: vec!["Usa /a o /b para salir.".into()],
        });
        (result, model_input(&request.join().unwrap().1))
    };
    let (first, _) = run(PartialRows::new(), r#"{"translations":{"0":" ","1":null,"2":"чтобы выйти."}}"#);
    let stats = first.fields.unwrap();
    assert_eq!((stats.empty, stats.wrong_type, stats.invalid), (1, 1, 2));
    assert_eq!(first.replies[0].partial, [None, None, Some("чтобы выйти.".into())]);
    assert_eq!(first.replies[0].status, 12);
    let (again, request) = run([(0, first.replies[0].partial.clone())].into(),
        r#"{"translations":{"0":"Введи","1":"или /подмена"}}"#);
    assert_eq!(request, json!({"target":{"0":"Usa","1":"o"}}));
    assert_eq!(again.replies[0].status, 12);
    assert!(again.replies[0].text.is_empty() && again.replies[0].partial.is_empty());
    let (ok, request) = run([(0, vec![Some("Введи /a".into()), None, Some("чтобы выйти.".into())])].into(),
        r#"{"translations":{"1":"или","0":"Введи"}}"#);
    assert_eq!(request, json!({"target":{"0":"Usa","1":"o"}}));
    assert_eq!(ok.replies[0].text, "Введи /a или /b чтобы выйти.");
}

#[test]
fn rejected_name_in_a_help_message_can_be_declined_without_losing_valid_suggestions() {
    let source = "\x1eComando desconocido (\x1f/encenderapagarneon\x1f) utiliza /ayuda o /duda si necesitas soporte.";
    let response = chat(&json!({
        "translations":[[0,"Неизвестная команда ("],[1,") используй"],[2,"или"],[3,"для помощи."]],
        "category":"Помощь","commands":{
            "/encenderapagarneon":null,
            "/ayuda":{"basis":"instructed","action":"Вызвать помощь"},"/duda":{"basis":"instructed","action":"Задать вопрос"}
        }
    }).to_string());
    let (addr, received) = server(200, response.to_string());
    let route = Route {
        profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
        id: 46, retry: PartialRows::new(), categories: vec![], dictionary: ["/encenderapagarneon","/ayuda","/duda"].map(str::to_owned).to_vec(),
        command: None, surface: 1, fields: vec![], context: vec![], items: vec![source.into()],
    });
    let (_, body) = received.join().unwrap();
    let prompt = body["messages"][0]["content"].as_str().unwrap();
    assert!(prompt.contains("skip the rejected command") && prompt.contains("suggested alternatives"));
    let input = model_input(&body);
    assert_eq!(input["target"], json!({"0":"Comando desconocido (","1":") utiliza","2":"o","3":"si necesitas soporte."}));
    assert_eq!(input["context"]["originals"][0]["text"], source[1..].replace('\x1f', ""));
    assert_eq!(result.commands[0], ["/encenderapagarneon", "", ""]);
    assert_eq!(result.commands[1], ["/ayuda", "Помощь", "Вызвать помощь"]);
    assert_eq!(result.commands[2], ["/duda", "Помощь", "Задать вопрос"]);
    assert_eq!(result.replies[0].text, "0:Неизвестная команда (\x1f1:/encenderapagarneon\x1f2:) используй /ayuda или /duda для помощи.");
}

#[test]
fn dictionary_can_decline_every_candidate_or_explain_identically_quoted_names() {
    let route = Route { profile: fixture(2), pair: "es-ru".into(), probe: false, catalog: false,
        fallback: None, cpu: false };
    for (source, response, accepted) in [
        ("No existen (/entrar) ni \"/salir\".",
            json!({"category":"","commands":{"/entrar":null,"/salir":null}}), false),
        ("Usa (/entrar) para entrar y \"/salir\" para salir.",
            json!({"category":"Дом","commands":{
                "/entrar":{"basis":"instructed","action":"войти"},
                "/salir":{"basis":"instructed","action":"выйти"}
            }}), true),
    ] {
        let (addr, received) = server(200, chat(&response.to_string()).to_string());
        let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
            id: 51, retry: PartialRows::new(), categories: vec![], command: None, surface: 512,
            dictionary: vec!["/entrar".into(), "/salir".into()],
            fields: vec![], context: vec![], items: vec![source.into()],
        });
        let (_, body) = received.join().unwrap();
        let input = model_input(&body);
        assert_eq!(input["target"][0]["text"], source);
        assert_eq!(input["context"]["dictionary"], json!(["/entrar", "/salir"]));
        assert!(body["messages"][0]["content"].as_str().unwrap().contains("null for every key"));
        assert_eq!(result.replies[0].status, 2);
        if accepted {
            assert_eq!(result.commands, [["/entrar","Дом","войти"],["/salir","Дом","выйти"]]);
        } else {
            assert_eq!(result.commands, [["/entrar","",""],["/salir","",""]]);
        }
    }
}

#[test]
fn dictionary_does_not_treat_free_text_or_an_error_as_a_positive_decision() {
    let response = chat(&json!({
        "category":"Помощь","commands":{
            "/typo":"неизвестная команда",
            "/guess":{"basis":"maybe","action":"закрыть"},
            "/bad":{"basis":"rejected","action":["Игровые действия","закрыть"]},
            "/ambiguous":{"basis":"unclear","action":"команда не найдена"},
            "/help":{"basis":"instructed","action":"открыть справку"}
        }
    }).to_string());
    let (addr, received) = server(200, response.to_string());
    let mut profile = fixture(2);
    profile.format = 1;
    let route = Route { profile, pair: "es-ru".into(), probe: false, catalog: false, fallback: None, cpu: false };
    let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
        id: 47, retry: PartialRows::new(), categories: vec![], command: None, surface: 512,
        dictionary: ["/typo","/guess","/bad","/ambiguous","/help"].map(str::to_owned).to_vec(),
        fields: vec![], context: vec![], items: vec!["/typo /guess /bad /ambiguous. Usa /help.".into()],
    });
    received.join().unwrap();
    assert_eq!(result.commands, [
        ["/bad", "", ""], ["/ambiguous", "", ""], ["/help", "Помощь", "открыть справку"]
    ]);
}

#[test]
fn transport_help_shares_one_request_and_category_across_sections() {
    let items = [
        "[VEHÍCULOS] /registrar /(encender)(apagar)neon",
        "[AERONAVES] /radar /trafico",
        "[MOTOS/BICICLETAS] /atar /desatar",
        "[DEPÓSITO] /pagardeposito",
        "[________ AYUDA DE TRANSPORTE ________]",
        "[VEHÍCULOS] /papeles /llaves /radio /llenar /lata /usar /aceite",
        "[VEHÍCULOS] /localizar /cinturon /ver /asiento /bloqueo /motor /maletero /guantera",
        "[VEHÍCULOS] /luces /capo /(panel)ventanilla /estacionar /(q)letrero /autopartes /metermoto",
        "[VEHÍCULOS] /prestar /quitar /tirar /transferir /vender /reportar",
    ];
    let names: Vec<_> = items.iter().flat_map(|s| samp_text::Document::commands_in(s))
        .flat_map(samp_text::command_variants).collect();
    assert_eq!(names.len(), 38);
    let mut actions: Value = names.iter().map(|name| (name.clone(), json!({"basis":"listed","action":"Drive"}))).collect();
    actions["/encenderneon"]["action"] = json!("Turn neon on");
    actions["/apagarneon"]["action"] = json!("Turn neon off");
    let response = chat(&json!({
        "translations": (0..items.len()).map(|i| if i == 4 {
            json!([i, "[________ TRANSPORT HELP ________]"])
        } else {
            json!([i, "[Vehicles]"])
        }).collect::<Vec<_>>(),
        "vocabulary":{"category": "Transport", "commands": actions}
    }).to_string());
    let (addr, received) = server(200, response.to_string());
    let route = Route {
        profile: fixture(2), pair: "es-en".into(), probe: false, catalog: false,
        fallback: None, cpu: false,
    };
    let result = batch::translate(&Client::new(addr), &route, Batch { example:None,
        id: 44, retry: PartialRows::new(), categories: vec![], dictionary: names.clone(), command: None, surface: 1,
        fields: vec![], context: vec![], items: items.map(str::to_owned).to_vec(),
    });
    let (_, body) = received.join().unwrap();
    let input = model_input(&body);
    assert_eq!(input["context"]["dictionary"], json!(names));
    let mut originals = input["context"]["originals"].as_array().unwrap().iter();
    for (i, row) in items.iter().enumerate() {
        if i == 4 {
            assert_eq!(input["target"]["4"], *row);
        } else {
            assert_eq!(originals.next().unwrap(), &json!({"keys":[i],"text":row}));
        }
    }
    let schema = &body["response_format"]["json_schema"]["schema"];
    assert_eq!(schema["required"], json!(["translations", "vocabulary"]));
    let commands = &schema["properties"]["vocabulary"]["properties"]["commands"];
    assert_eq!(commands["required"], json!(names));
    assert_eq!(commands["properties"].as_object().unwrap().len(), 38);
    assert_eq!(input["target"]["0"], "[VEHÍCULOS]");
    assert_eq!(result.replies[0].text, "[Vehicles] /registrar /(encender)(apagar)neon");
    assert_eq!(result.commands[1], ["/encenderneon", "Transport", "Turn neon on"]);
    assert_eq!(result.commands[2], ["/apagarneon", "Transport", "Turn neon off"]);
    assert_eq!(result.replies.len(), items.len());
    assert!(result.replies.iter().all(|r| r.status == 2));
    assert_eq!(result.commands.len(), 38);
    for (entry, name) in result.commands.iter().zip(names) {
        assert_eq!(entry[0], name);
        assert_eq!(entry[1], "Transport");
    }
}

#[test]
fn cache_advice_shares_a_translation_and_accepts_unknown_verdict(){
    let route=Route{profile:fixture(2),pair:"es-ru".into(),probe:false,catalog:false,fallback:None,cpu:false};
    for decision in ["independent","unsupported"]{
        let response=json!({"translations":[[0,"Северный порт"]],"translations_cache":decision});
        let (addr,request)=server(200,chat(&response.to_string()).to_string());
        let result=batch::translate(&Client::new(addr),&route,Batch{
            example:Some(["Puerto del Sur".into(),"Южный порт".into()]),
            id:70,surface:8,retry:PartialRows::new(),command:None,fields:vec![],context:vec![],
            items:vec!["Puerto del Norte".into()],categories:vec![],dictionary:vec![],
        });
        let (_,body)=request.join().unwrap();
        assert_eq!(body["stream"],true);
        assert_eq!(model_input(&body)["cache_example"][0],"Puerto del Sur");
        assert_eq!(result.replies[0].text,"Северный порт");
        assert_eq!(result.replies[0].advice.as_deref(),(decision=="independent").then_some(decision));
    }
}
