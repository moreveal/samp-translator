use super::*;
use crate::pipeline::{Output, render};
use samp_text::{Document, Page};
use std::io::{BufRead, BufReader, Read, Write};
use std::time::Duration;

#[test]
fn llm_limits_are_automatic_for_new_and_saved_profiles() {
    let mut legacy = Settings::default();
    legacy.profiles[2].tokens = 256;
    legacy.profiles[7].tokens = 512;
    let encoded = serde_json::to_vec(&legacy).unwrap();
    let mut cfg = serde_json::from_slice::<SavedSettings>(&encoded).unwrap().restore();
    assert_eq!(cfg.profiles[2].tokens, LLM_TOKENS);
    assert_eq!(cfg.profiles[7].tokens, LLM_TOKENS);
    assert_eq!(cfg.profiles[11].tokens, 256);
    cfg.profiles[2].tokens = 512;
    let encoded = serde_json::to_vec(&SavedSettings::from_settings(cfg)).unwrap();
    let old = serde_json::from_slice::<Settings>(&encoded).unwrap();
    assert!(old.valid() && old.profiles.iter().all(|p| p.tokens <= 4096));
    let current = serde_json::from_slice::<SavedSettings>(&encoded).unwrap().restore();
    assert_eq!(current.profiles[2].tokens, LLM_TOKENS);
    assert_eq!(current.profiles[7].tokens, LLM_TOKENS);
}

fn endpoint(response: &'static str, code: u16) -> (Profile, std::thread::JoinHandle<String>) {
    let (p, listener) = local_profile();
    let task = std::thread::spawn(move || {
        respond(&listener, code, serde_json::json!({"translation":response}))
    });
    (p, task)
}
fn local_profile() -> (Profile, std::net::TcpListener) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut p = Profile::preset(10);
    p.url = format!("http://{}/v1", listener.local_addr().unwrap());
    p.model = "fixture".into();
    (p, listener)
}
fn respond(listener: &std::net::TcpListener, code: u16, content: serde_json::Value) -> String {
    let data = respond_input(listener, code, content);
    assert!(data["context"]["surface"].is_string());
    let target = &data["target"];
    target.as_str().map(str::to_owned).unwrap_or_else(|| target.to_string())
}
fn accept_request(listener: &std::net::TcpListener) -> (std::net::TcpStream, serde_json::Value) {
    read_request(listener.accept().unwrap().0)
}
fn read_request(socket: std::net::TcpStream) -> (std::net::TcpStream, serde_json::Value) {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut input = BufReader::new(&socket);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert!(input.read_line(&mut head).unwrap() > 0)
    }
    let n = head
        .to_lowercase()
        .lines()
        .find_map(|s| {
            s.strip_prefix("content-length: ")
                .and_then(|v| v.parse().ok())
        })
        .unwrap();
    let mut bytes = vec![0; n];
    input.read_exact(&mut bytes).unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    (socket, body)
}
fn respond_input(listener: &std::net::TcpListener, code: u16, content: serde_json::Value) -> serde_json::Value {
    let (mut socket, body) = accept_request(listener);
    let data=serde_json::json!({"choices":[{"finish_reason":"stop","message":{"content":content.to_string()}}]}).to_string();
    write!(socket,"HTTP/1.1 {code} Test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",data.len(),data).unwrap();
    let raw = body["messages"][1]["content"].as_str().unwrap();
    serde_json::from_str(raw).unwrap()
}
fn chat_row(body: &str) -> crate::client::Row {
    crate::client::Row {
        body: body.as_bytes().to_vec(), prefix: b"Private prefix".to_vec(),
        stamp: 0, slot: 0, color: 0, prefix_color: 0,
    }
}

#[test]
fn chat_history_keeps_server_hints_and_numbers_only_for_llms() {
    for (input, output) in [(2, 1), (0, 10), (3, 2), (1, 0), (1, 11)] {
        let cfg = Settings { input, output, ..Default::default() };
        PATH_CONTEXT.with_borrow_mut(|path| *path = Some((cfg.into(), PathBuf::new(), 1)));
        let rows = ["old", "first", "/help - commands", "{FFFFFF}second", "try /help", "123", "last"]
            .map(chat_row);
        update_chat_history(&rows, Page::Utf8);
        let texts: Vec<_> = chat_context(&[]).into_iter().map(|row| row.text).collect();
        if matches!(input, 2 | 3) || matches!(output, 2 | 10) {
            assert_eq!(texts, ["old", "first", "/help - commands", "second", "try /help", "123", "last"]);
        } else {
            assert!(texts.is_empty());
        }
        update_chat_history(&[], Page::Utf8);
        assert!(chat_context(&[]).is_empty());
    }
    PATH_CONTEXT.with_borrow_mut(|path| *path = None);
}
#[test]
fn chat_and_reply_context_keep_available_history_and_separate_window_fields() {
    let cfg = Settings {
        input: 2,
        ..Default::default()
    };
    PATH_CONTEXT.with_borrow_mut(|path| *path = Some((cfg.into(), PathBuf::new(), 1)));
    let rows: Vec<_> = (0..80).map(|i| chat_row(&format!("message {i}"))).collect();
    update_chat_history(&rows, Page::Utf8);
    let incoming = chat_context(&[]);
    assert_eq!(incoming.len(), 80);
    set_draft_context(123, 128, Some("Choose a destination\nStation".into()));
    assert_eq!(draft_context(64, &[]), incoming);
    let reply = draft_context(128, &[]);
    assert_eq!(&reply[..80], incoming.as_slice());
    assert_eq!(reply[81].text, "Station");
    assert_eq!(reply[81].field.unwrap().role, Role::Body);
    DRAFT_CONTEXT.with_borrow_mut(|v| *v = None);
    update_chat_history(&[], Page::Utf8);
    PATH_CONTEXT.with_borrow_mut(|path| *path = None);
}

#[test]
fn chat_context_uses_only_native_prefixes_and_refills_from_older_rows() {
    let cfg = Settings { input: 2, ..Default::default() };
    PATH_CONTEXT.with_borrow_mut(|path| *path = Some((cfg.into(), PathBuf::new(), 1)));
    let mut rows = ["old", "Kim says hello", "hello", "long", "same", "same", "now", "{FFFFFF} "]
        .map(chat_row);
    rows[1].prefix.clear();
    rows[2].prefix = b"Kim:".to_vec();
    rows[3].body = vec![b'x'; 300];
    rows[3].prefix = b"  :".to_vec();
    rows[4].prefix = b"  ".to_vec();
    update_chat_history(&rows, Page::Utf8);
    let history = chat_context(&["now".into()]);
    assert_eq!(history.len(), 6);
    assert_eq!(history[0].text, "old");
    assert_eq!(history[1].text, "Kim says hello");
    assert_eq!(history[1].prefix, None);
    assert_eq!(history[2].prefix.as_deref(), Some("Kim"));
    assert_eq!(history[3].text.len(), 300);
    assert!(history[3].prefix.is_none() && history[4].prefix.is_none());
    assert_eq!(history[4].text, history[5].text);
    let repeated = chat_context(&["same".into()]);
    assert!(repeated.iter().all(|r| r.text != "same"));
    let styled = chat_context(&["\x1eKim says \x1fhello".into()]);
    assert!(styled.iter().all(|r| r.text != "Kim says hello"));
    update_chat_history(&[], Page::Utf8);
    PATH_CONTEXT.with_borrow_mut(|path| *path = None);
}

fn translate(s: &mut Service, input: &str, live: bool) -> Option<String> {
    let doc = Document::new(input.as_bytes(), Page::Utf8, &[]).unwrap();
    let start = Instant::now();
    loop {
        assert!(start.elapsed() < Duration::from_secs(20) && s.poll());
        match render(&doc, s, 1, live) {
            Output::Pending => std::thread::sleep(Duration::from_millis(5)),
            result => return result.tagged(0xffffff),
        }
    }
}
#[test]
fn llm_accepts_complete_command_lists_and_checks_run_structure() {
    use crate::alignment::validate_llm;
    let source = "[Vehicle] /llenar /motor 2";
    assert!(validate_llm(source, "[Транспорт] /llenar /motor 2"));
    for bad in [
        "[Транспорт] /заправить /мотор 2", "[Транспорт] /llenar 2",
        "[Транспорт] /llenar /motor /motor 2", "[Транспорт] /motor /llenar 2",
        "[Транспорт] /Llenar /motor 2", "[Транспорт] /llenar /motorчик 2",
        "[Транспорт] /llenar /motor /новая 2", "[Транспорт] 2",
    ] {
        assert!(!validate_llm(source, bad), "{bad}");
    }
    assert!(!validate_llm("Cars/Bikes", "Машины /выход"));
    assert!(validate_llm("Cars/Bikes 1/2", "Машины/Велосипеды 1/2"));
    let list = "\x1e[Cars] \x1f/motor /(open)(close)door /motor";
    assert!(validate_llm(list, "0:[Авто] \x1f1:/motor /(open)(close)door /motor"));
    assert!(!validate_llm(list, "0:[Авто] \x1f1:/motor /opendoor /closedoor /motor"));
    assert!(!validate_llm(list, "0:[Авто] \x1f1:/motor /(open)(close)door"));
    assert!(!validate_llm(list, "0:[Авто] \x1f1:/мотор /(open)(close)door /motor"));
    assert!(!crate::contract::valid_online_text(source, "[Транспорт] /llenar /motor 2"));
    let styled = "\x1ePay \x1f$20\x1f now";
    assert!(validate_llm(styled, "0:Оплати \x1f1:$20\x1f2: сейчас"));
    assert!(!validate_llm(styled, "3:Оплати $20"));
    assert!(validate_llm("Description", &"Описание ".repeat(100)));
    assert!(!validate_llm("Description", &"а".repeat(4097)));
}

const LOGIN_HELP: [&str; 2] = [
    "Usa {FFFF00}/soynuevo{FFFFFF} para leer las preguntas frecuentes o {FFFF00}/duda{FFFFFF} para contactar un ayudante.",
    "Has recuperado tu racha de {5DB145}4 horas de conexión{ffffff} con éxito. Usa {FFFF00}/racha{ffffff} para mirar las recompensas.",
];

#[test]
fn login_help_keeps_commands_out_of_local_translation() {
    use crate::pipeline::{Alignment, Answer, Engine};
    struct Local;
    impl Engine for Local {
        fn alignment(&self) -> Alignment { Alignment::ColorsAndIntegers }
        fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
            assert!(!text.contains('/'));
            if text.starts_with('\x1e') { return Answer::Failed; }
            Answer::Final("Текст")
        }
    }
    for source in LOGIN_HELP {
        let doc = Document::new(source.as_bytes(), Page::Utf8, &[]).unwrap();
        let out = render(&doc, &mut Local, 1, false).tagged(0xffffff).unwrap();
        assert!(out.contains("Текст"));
        let translated = Document::new(out.as_bytes(), Page::Utf8, &[]).unwrap();
        let commands = |doc: &Document| {
            let mut color = None;
            let mut values = Vec::new();
            for (kind, text) in doc.spans() {
                match kind {
                    samp_text::Kind::Color(c) => color = Some(c),
                    samp_text::Kind::Command => values.push((color, text.to_owned())),
                    _ => {}
                }
            }
            values
        };
        assert_eq!(commands(&doc), commands(&translated), "{out}");
    }
}

#[test]
#[ignore = "requires the embedded worker"]
fn login_help_translates_a_mixed_colored_chat_batch_in_one_request() {
    login_help_batch(false);
}

#[test]
#[ignore = "requires the embedded worker"]
fn login_help_retries_only_two_rejected_fields_of_nine() {
    login_help_batch(true);
}

fn login_help_batch(reject_fields: bool) {
    use serde_json::json;
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-login-{reject_fields}-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let task = std::thread::spawn(move || {
        let mut response = json!({"translations":{
            "0":[{"source":0,"text":"Добро пожаловать, "},{"source":1,"text":"Sam Lee"}],
            "1":"Введи", "2":"чтобы прочитать ответы на частые вопросы, или",
            "3":"чтобы связаться с помощником.",
            "4":"Ты восстановил серию из", "5":"4 часов в игре", "6":"без перерыва. Введи",
            "7":"чтобы посмотреть награды.", "8":"У тебя нет дома."
        }});
        let input = if reject_fields {
            // Same field counts as the failed login batch. Simulate a model
            // that copies commands from context into two prose slots.
            response["translations"]["1"] = json!("Введи /soynuevo");
            response["translations"]["6"] = json!("без перерыва. Введи /награды");
            let (mut socket, body) = accept_request(&listener);
            assert_eq!(body["stream"], true);
            let frame = json!({"choices":[{"delta":{"content":response.to_string()},"finish_reason":"stop"}]});
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {frame}\n\ndata: [DONE]\n\n").unwrap();
            drop(socket);
            let retry = respond_input(&listener, 200, json!({"translations":{
                "0":"Введи","1":"без перерыва. Введи"
            }}));
            assert_eq!(retry, json!({"target":{"0":"Usa","1":"con éxito. Usa"}}));
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap()
        } else {
            respond_input(&listener, 200, response)
        };
        assert_eq!(input["target"], json!({
            "0":{"runs":["Bienvenido/a, ","Sam Lee"]},
            "1":"Usa","2":"para leer las preguntas frecuentes o","3":"para contactar un ayudante.",
            "4":"Has recuperado tu racha de","5":"4 horas de conexión","6":"con éxito. Usa",
            "7":"para mirar las recompensas.","8":"No tienes casa."
        }));
        assert_eq!(input["context"]["originals"][0]["keys"], json!([1,2,3]));
        assert_eq!(input["context"]["originals"][1]["keys"], json!([4,5,6,7]));
        assert!(input["context"].get("dictionary").is_none());
    });
    let route = Route { profile, pair: "es-ru".into(), fallback: None, probe: false, catalog: false, cpu: false };
    let mut s = Service::network(root, "es-ru", route).unwrap();
    s.remote = Some(10);
    s.selected = 1;
    let docs = ["Bienvenido/a, {8477B7}Sam Lee", LOGIN_HELP[0], LOGIN_HELP[1], "No tienes casa."]
        .map(|s| Document::new(&Page::Cp1252.encode_display(s, 512).unwrap(), Page::Cp1252, &[]).unwrap());
    let start = Instant::now();
    let tick = |s: &mut Service| {
        assert!(s.poll() && start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    };
    while !s.ready { tick(&mut s); }
    for doc in &docs { assert!(matches!(render(doc, &mut s, 1, false), Output::Pending)); }
    while s.busy() { tick(&mut s); }
    task.join().unwrap();
    let output = docs.map(|doc| render(&doc, &mut s, 1, false).tagged(0xffffff).unwrap());
    assert_eq!(output, [
        "Добро пожаловать, {8477B7}Sam Lee",
        "Введи {FFFF00}/soynuevo{FFFFFF} чтобы прочитать ответы на частые вопросы, или {FFFF00}/duda{FFFFFF} чтобы связаться с помощником.",
        "Ты восстановил серию из {5DB145}4 часов в игре{FFFFFF} без перерыва. Введи {FFFF00}/racha{FFFFFF} чтобы посмотреть награды.",
        "У тебя нет дома."
    ]);
}

#[test]
#[ignore = "requires the embedded worker"]
fn streamed_chat_is_visible_before_the_dictionary_and_reassembles_colored_commands() {
    use serde_json::json;
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-stream-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let task = std::thread::spawn(move || {
        let (mut socket, body) = accept_request(&listener);
        assert_eq!(body["stream"], true);
        let input: serde_json::Value = serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(input["target"], json!({"0":"Ayuda de transporte","1":"[VEHÍCULO]:",
            "2":"[AERONAVES]:","3":"(piloto con 2 puntos)"}));
        assert_eq!(input["context"]["originals"][0]["text"], "[VEHÍCULO]: /llaves  /(open)(close)door");
        let names = input["context"]["dictionary"].as_array().unwrap();
        assert_eq!(names.len(), 5);
        assert_eq!(input["context"]["categories"], json!(["Деньги", "Работа", "Связь", "Транспорт"]));
        let actions: serde_json::Value = names.iter().map(|name| (name.as_str().unwrap().to_owned(),json!({"basis":"listed","action":"Действие"}))).collect();
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nConnection: close\r\n\r\n").unwrap();
        let mut delta = |text: &str| {
            let frame = json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":null}]});
            write!(socket, "data: {frame}\r\n\r\n").unwrap();
            socket.flush().unwrap();
        };
        delta(r#"{"translations":{"1":"[Тран"#);
        delta(r#"спорт]:","2":"[Авиация]:""#);
        // Never send the other fields until the first row is actually rendered.
        wait.recv_timeout(Duration::from_secs(8)).unwrap();
        delta(r#","3":"(пилот с 2 очками)","0":"Помощь по транспорту"}"#);
        wait.recv_timeout(Duration::from_secs(8)).unwrap();
        delta(&format!(",\"vocabulary\":{{\"category\":\"транспорт\",\"commands\":{actions}}}}}"));
        write!(socket, "data: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\ndata: [DONE]\n\n").unwrap();
    });
    crate::dictionary::preview(&root, 70, || {
        let route = Route { profile, pair: "es-ru".into(), fallback: None, probe: false, catalog: false, cpu: false };
        let mut s = Service::network(root.clone(), "es-ru", route).unwrap();
        s.remote = Some(10);
        s.selected = 1;
        let docs = ["Ayuda de transporte", "[VEHÍCULO]:{b2ffcd} /llaves  /(open)(close)door",
            "[AERONAVES]:{fdbcbc} /radaraereo (piloto con 2 puntos) /togtraficoaereo"]
            .map(|s| Document::new(s.as_bytes(), Page::Utf8, &[]).unwrap());
        let start = Instant::now();
        let tick = |s: &mut Service| {
            assert!(s.poll() && start.elapsed() < Duration::from_secs(15));
            std::thread::sleep(Duration::from_millis(2));
        };
        while !s.ready { tick(&mut s); }
        for doc in &docs { assert!(matches!(render(doc, &mut s, 1, false), Output::Pending)); }
        let next = |s: &mut Service, doc: &Document| loop {
            tick(s);
            if let Some(text) = render(doc, s, 1, false).tagged(0xffffff) { break text; }
        };
        assert_eq!(next(&mut s, &docs[1]), "[Транспорт]:{B2FFCD} /llaves  /(open)(close)door");
        assert!(s.busy());
        assert!(matches!(render(&docs[2], &mut s, 1, false), Output::Pending));
        release.send(()).unwrap();
        assert_eq!(next(&mut s, &docs[2]), "[Авиация]:{FDBCBC} /radaraereo (пилот с 2 очками) /togtraficoaereo");
        assert_eq!(next(&mut s, &docs[0]), "Помощь по транспорту");
        assert!(s.busy() && !root.join("fixture-commands.json").exists());
        release.send(()).unwrap();
        while s.busy() { tick(&mut s); }
        let book: serde_json::Value = serde_json::from_slice(&std::fs::read(root.join("fixture-commands.json")).unwrap()).unwrap();
        assert_eq!(book["rows"]["/opendoor"][0], "Транспорт");
        assert_eq!(book["rows"]["/closedoor"][0], "Транспорт");
        1
    });
    task.join().unwrap();
}

#[test]
#[ignore = "requires the embedded worker"]
fn llm_collects_incoming_chat_across_frames_in_one_http_request() {
    use serde_json::json;
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-window-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let task = std::thread::spawn(move || {
        let idle = respond_input(&listener, 200, json!({"translation":"Привет"}));
        let burst = respond_input(&listener, 200, json!({"translations":[
            [0, "Первое"], [1, "Второе"]
        ]}));
        (idle, burst)
    });
    let route = Route { profile, pair: "en-ru".into(), fallback: None, probe: false, catalog: false, cpu: false };
    let mut s = Service::network(root, "en-ru", route).unwrap();
    s.selected = 1;
    s.remote = Some(10);
    let start = Instant::now();
    while !s.ready {
        assert!(s.poll() && start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    }
    let first = Instant::now();
    s.request("Hello");
    assert!(s.poll());
    while s.busy() {
        assert!(s.poll() && first.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(s.cache["Hello"], "Привет");
    s.request("First");
    assert!(s.poll());
    s.request("Second");
    while s.busy() {
        assert!(s.poll() && first.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2));
    }
    let (idle, input) = task.join().unwrap();
    assert_eq!(idle["target"], "Hello");
    assert_eq!(input["target"], json!([{"id":0,"text":"First"}, {"id":1,"text":"Second"}]));
    assert_eq!(s.cache["First"], "Первое");
    assert_eq!(s.cache["Second"], "Второе");
}

#[test]
#[ignore = "requires the embedded worker"]
fn llm_receives_whole_numbered_lines_without_repeating_the_target() {
    use serde_json::json;
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-numbers-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let task = std::thread::spawn(move || {
        let first = respond_input(&listener, 200, json!({"translation":"{FF0000}Мне нужно 2 билета"}));
        let retry = respond_input(&listener, 200, json!({"translation":"Мне нужно 2 билета"}));
        let next = respond_input(&listener, 200, json!({"translations":[[0,"[007] 14:30 Цена $500"]]}));
        (first, retry, next)
    });
    let route = Route { profile, pair: "en-ru".into(), fallback: None, probe: false, catalog: false, cpu: false };
    let mut service = Service::network(root, "en-ru", route).unwrap();
    service.remote = Some(17);
    service.selected = 1;
    let cfg = Settings { input: 10, ..Default::default() };
    PATH_CONTEXT.with_borrow_mut(|path| *path = Some((cfg.into(), PathBuf::new(), 1)));
    let input = "I need 2 tickets";
    let mut rows = ["Tickets cost $50", input].map(chat_row);
    rows[0].prefix.clear();
    update_chat_history(&rows, Page::Utf8);
    assert_eq!(translate(&mut service, input, false).as_deref(), Some("Мне нужно 2 билета"));
    assert_eq!(translate(&mut service, "[007] 14:30 Price $500 /llenar /motor", false).as_deref(),
        Some("[007] 14:30 Цена $500 /llenar /motor"));
    let (first, retry, next) = task.join().unwrap();
    assert_eq!(first, json!({"context":{"surface":"incoming chat","references":[{"text":"Tickets cost $50"}]},
        "target":input}));
    assert_eq!(retry, first);
    assert_eq!(next["context"]["originals"][0]["text"], "[007] 14:30 Price $500 /llenar /motor");
    assert_eq!(next["target"]["0"], "[007] 14:30 Price $500");
    update_chat_history(&[], Page::Utf8);
    PATH_CONTEXT.with_borrow_mut(|path| *path = None);
}

#[test]
#[ignore = "requires the embedded worker"]
fn gta_color_links_survive_worker_batch_and_warm_screen_replay() {
    use samp_text::glyphs::{self, Surface, SAN_LTD};
    use serde_json::json;
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-screen-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let task = std::thread::spawn(move || {
        respond_input(&listener, 200, json!({"translations":[
            {"id":0,"translation":[{"source":0,"text":"Трава "},{"source":1,"text":"скошена."}]}
        ]}))
    });
    let route = Route { profile, pair: "es-ru".into(), fallback: None, probe: false, catalog: false, cpu: false };
    let mut service = Service::network(root, "es-ru", route).unwrap();
    service.remote = Some(10);
    service.selected = 16;
    let start = Instant::now();
    let tick = |s: &mut Service| {
        assert!(s.poll() && start.elapsed() < Duration::from_secs(12));
        std::thread::sleep(Duration::from_millis(2));
    };
    while !service.ready { tick(&mut service); }
    let read = |surface, raw: &[u8]| {
        glyphs::decode(surface, raw, Page::Cp1252, None, |_| panic!()).unwrap().unwrap()
    };
    let first = read(Surface::GameText, b"C\x9Esped ~g~cortado.");
    assert!(matches!(render(first.document(), &mut service, 16, false), Output::Pending));
    while service.busy() { tick(&mut service); }
    let input = task.join().unwrap();
    assert_eq!(input["target"], json!([{"id":0,"runs":["Césped ", "cortado."]}]));
    let next = read(Surface::TextDraw { font: 2 }, b"C\xe9sped ~b~~h~cortado.");
    for (field, expected) in [(first, "Трава ~g~скошена."), (next, "Трава ~b~~h~скошена.")] {
        let value = render(field.document(), &mut service, 16, false).tagged(0xffffff).unwrap();
        assert_eq!(value, expected);
        assert!(glyphs::encode_native(field.document(), &value, Some(SAN_LTD), 127).is_ok());
        assert!(!service.busy());
    }
}

#[test]
#[ignore = "requires the embedded worker"]
fn dialog_keeps_fields_and_color_links_in_one_request() {
    use crate::contract::{Field, Role};
    use serde_json::json;
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-document-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let task = std::thread::spawn(move || {
        respond(&listener, 200, json!({"translations":[
            {"id":2,"translation":[{"source":1,"text":"Blue "},{"source":0,"text":"door"}]},
            {"id":0,"translation":[{"source":0,"text":"General Help"}]},
            {"id":1,"translation":[{"source":0,"text":"2. "},{"source":1,"text":"Jobs"}]}
        ]}))
    });
    let route = Route { profile, pair: "pt-en".into(), fallback: None, probe: false, catalog: false, cpu: false };
    let mut s = Service::network(root, "pt-en", route).unwrap();
    let start = Instant::now();
    while !s.ready {
        assert!(s.poll() && start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    let fields = [(Role::Title,"Ajuda geral"), (Role::Cell, "{FFFF00}2. {FFFFFF}Empregos"),
        (Role::Cell, "{00FF00}Porta {0000FF}azul")];
    let mut values = Vec::new();
    loop {
        values.clear();
        for (row, (role, raw)) in fields.iter().enumerate() {
            s.field = Some(Field { document: 0, role: *role, row, column: 0 });
            let doc = Document::new(raw.as_bytes(), Page::Utf8, &[]).unwrap();
            if let Some(value) = render(&doc, &mut s, 2, false).tagged(0) { values.push(value); }
        }
        if values.len() == fields.len() { break; }
        assert!(s.poll() && start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(2));
    }
    let body: serde_json::Value = serde_json::from_str(&task.join().unwrap()).unwrap();
    assert_eq!(body[0]["field"]["role"], "title");
    assert_eq!(body[1]["runs"], json!(["2. ", "Empregos"]));
    assert_eq!(body[2]["runs"], json!(["Porta ", "azul"]));
    assert_eq!(values, ["General Help", "{FFFF00}2. {FFFFFF}Jobs", "{0000FF}Blue {00FF00}door"]);
    assert!(!s.busy());
}

#[test]
#[ignore = "requires the embedded worker"]
fn partial_batch_retries_only_the_rejected_fragment_over_http() {
    use serde_json::json;
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-partial-{}", std::process::id()));
    let (profile, listener) = local_profile();
    let task = std::thread::spawn(move || {
        let batch = respond(
            &listener,
            200,
            json!({"translations":[
                {"id": 1, "translation": "/command"},
                {"id": 0, "translation": "км/ч"},
                {"id": 2, "translation": "Нажмите {E}"},
                {"id": 3, "translation": "Шанс 50 на 50"}
            ]}),
        );
        let retry = respond(&listener, 200, json!({"translation":"Скорость"}));
        (batch, retry)
    });
    let route = Route {
        profile,
        pair: "en-ru".into(),
        fallback: None,
        probe: false,
        catalog: false,
        cpu: false,
    };
    let mut s = Service::network(root.clone(), "en-ru", route).unwrap();
    s.selected = 1;
    let start = Instant::now();
    while !s.ready {
        assert!(start.elapsed() < Duration::from_secs(10) && s.poll());
        std::thread::sleep(Duration::from_millis(5));
    }
    s.request("kmh");
    s.request("Speed");
    s.request("Press {E}");
    s.request("Fifty-fifty chance");
    assert_eq!(
        translate(&mut s, "Speed", false).as_deref(),
        Some("Скорость")
    );
    assert_eq!(translate(&mut s, "kmh", false).as_deref(), Some("км/ч"));
    assert_eq!(
        translate(&mut s, "Press {E}", false).as_deref(),
        Some("Нажмите {E}")
    );
    assert_eq!(translate(&mut s, "Fifty-fifty chance", false).as_deref(), Some("Шанс 50 на 50"));
    let (batch, retry) = task.join().unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&batch).unwrap(),
        json!([
            {"id":0,"text":"kmh"},{"id":1,"text":"Speed"},
            {"id":2,"text":"Press {E}"},{"id":3,"text":"Fifty-fifty chance"}
        ])
    );
    assert_eq!(retry, "Speed");
    assert!(!s.busy() && s.failed.is_empty());
    let log = std::fs::read_to_string(root.join("startup.log")).unwrap();
    let first = log.lines().find(|line| line.contains("sent surface=1 rows=4 retry_of=0")).unwrap();
    let parent = first.split_once("batch=").unwrap().1.split_whitespace().next().unwrap();
    assert!(log.contains(&format!("sent surface=1 rows=1 retry_of={parent}")));
    assert!(log.contains("done ok=3 retry_rows=1"));
    assert!(log.contains("failure reason=invalid_response status=12 rows=1"));
    assert!(log.contains("done ok=1 retry_rows=0"));
    assert!(!log.contains("Speed") && !log.contains("Скорость") && !log.contains("/command"));
}

#[test]
#[ignore = "requires the embedded worker"]
fn online_embedded_loopback() {
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-{}", std::process::id()));
    let (profile, first) = endpoint("ignored", 429);
    let (backup, second) = endpoint("Привет", 200);
    let route = Route {
        profile,
        pair: "en-ru".into(),
        fallback: Some(backup),
        probe: false,
        catalog: false,
        cpu: false,
    };
    let mut s = Service::network(root.clone(), "en-ru", route).unwrap();
    assert!(translate(&mut s, "Hello {ff0000}world", false).is_none());
    for _ in 0..2 {
        assert_eq!(translate(&mut s, "Hello", true).as_deref(), Some("Привет"));
    }
    assert_eq!(first.join().unwrap(), "Hello");
    assert_eq!(second.join().unwrap(), "Hello");
    assert!(s.report.as_ref().unwrap().backup);
    assert!(!root.join("models").exists());
    let (profile, last) = endpoint("ignored", 403);
    let route = Route {
        profile,
        pair: "en-ru".into(),
        fallback: None,
        probe: false,
        catalog: false,
        cpu: true,
    };
    let mut failed = Service::network(root.clone(), "en-ru", route).unwrap();
    assert!(translate(&mut failed, "Hello", true).is_none());
    assert_eq!(last.join().unwrap(), "Hello");
    assert!(!root.join("models/en-ru").exists());
}
#[test]
#[ignore = "requires the embedded worker and installed models"]
fn online_installed_backup() {
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let (profile, task) = endpoint("ignored", 500);
    let mut s = Service::network(
        root,
        "en-ru",
        Route {
            profile,
            pair: "en-ru".into(),
            fallback: None,
            probe: false,
            catalog: false,
            cpu: true,
        },
    )
    .unwrap();
    let text = translate(&mut s, "Where is the airport?", false).unwrap();
    assert!(text.contains("аэропорт"));
    assert_eq!(task.join().unwrap(), "Where is the airport?");
}
#[test]
fn routes_are_isolated_and_never_chain() {
    let mut cfg = Settings::default();
    assert_eq!((cfg.input, cfg.output), (0, 0));
    cfg.input = 2;
    cfg.output = 10;
    cfg.backup = 2;
    cfg.profiles[2].key = "first".into();
    cfg.profiles[10].key = "second".into();
    let a = cfg.route(cfg.input, "en-ru", false);
    let b = cfg.route(cfg.output, "ru-en", false);
    assert!(a.fallback.is_none());
    assert_eq!(b.profile.key, "second");
    assert_eq!(b.fallback.unwrap().key, "first");
    assert!(cfg.route(cfg.output, "ru-en", true).fallback.is_none());
    cfg.backup = 15;
    assert!(cfg.route(cfg.input, "en-ru", false).cpu);
    assert!(!cfg.route(cfg.input, "en-ru", true).cpu);
    cfg.input = 99;
    assert!(!cfg.valid());
}

#[test]
fn only_effective_routes_invalidate_their_direction() {
    let mut cfg = Settings {
        input: 2,
        output: 10,
        ..Default::default()
    };
    let check = |old: &Settings, new: &Settings, incoming, outgoing| {
        let changed = old.changes(new);
        assert_eq!(
            (changed.incoming(), changed.outgoing()),
            (incoming, outgoing)
        );
        assert_eq!(new.changes(old), changed);
    };
    let mut next = cfg.clone();
    next.profiles[3].key = "unselected".into();
    next.saved.push(3);
    next.paths[0] = 2;
    check(&cfg, &next, false, false);
    next.profiles[2].model = "another-model".into();
    check(&cfg, &next, true, false);
    next.profiles[10].tokens /= 2;
    check(&cfg, &next, true, true);

    let mut next = cfg.clone();
    next.paths[7] = 2;
    check(&cfg, &next, false, true);
    cfg = next.clone();
    next.profiles[2].key = "rotated".into();
    check(&cfg, &next, true, true);
    next = cfg.clone();
    next.local_backup[6] = false;
    check(&cfg, &next, false, false);
    cfg = next.clone();
    check(&cfg, &next, false, false);

    cfg.paths[..6].fill(3);
    cfg.object_text.provider = 3;
    next = cfg.clone();
    next.input = 0;
    next.profiles[3].format = 1;
    check(&cfg, &next, false, false);
    next.paths[4] = 0;
    check(&cfg, &next, true, false);
    cfg = next.clone();
    next.local_backup[4] = true;
    check(&cfg, &next, false, false);
}

#[test]
#[ignore = "requires the embedded worker"]
fn catalog_refresh_ignores_saved_model_and_busy_status() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut profile = Profile::preset(10);
    profile.url = format!("http://{}/v1", socket.local_addr().unwrap());
    profile.model = "already-selected".into();
    let mut cfg = Settings::default();
    cfg.profiles.push(profile);
    cfg.saved.push(17);
    let task = std::thread::spawn(move || {
        for name in ["first", "replacement"] {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&client);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut request).unwrap() > 0);
            }
            assert!(request.starts_with("GET /v1/models HTTP/1.1"));
            assert!(!request.contains("already-selected"));
            let body = serde_json::json!({"data":[{"id":name}]}).to_string();
            write!(
                client,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        }
    });
    let old = std::mem::replace(
        &mut *STATE.lock().unwrap(),
        State {
            settings: cfg.clone(),
            ..Default::default()
        },
    );
    let mut session = Session {
        object_text: false,
        cfg,
        checks: vec![],
        mode: 1,
    };
    let mut form: Form = unsafe { std::mem::zeroed() };
    assert!(unsafe { online_form(17, &mut form, 0) });
    for expected in ["first", "replacement"] {
        STATE.lock().unwrap().stats[17].status = 14;
        assert!(unsafe { online_form(17, &mut form, 6) });
        assert!(STATE.lock().unwrap().stats[17].models.is_empty());
        let start = Instant::now();
        loop {
            session.tick(&root, 1);
            if session.checks.is_empty() {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(16));
            std::thread::sleep(Duration::from_millis(5));
        }
        let state = STATE.lock().unwrap();
        assert_eq!(state.stats[17].models, [expected]);
        assert_eq!(state.stats[17].catalog_status, 1);
        assert!(state.stats[10].models.is_empty());
        assert_eq!(read(&form.model), "already-selected");
    }
    task.join().unwrap();
    *STATE.lock().unwrap() = old;
    PATH_CONTEXT.with(|c| *c.borrow_mut() = None);
}

#[test]
fn adding_another_openai_model_preserves_the_original_and_active_routes() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let old = std::mem::take(&mut *STATE.lock().unwrap());
    let mut form: Form = unsafe { std::mem::zeroed() };
    assert!(unsafe { online_form(2, &mut form, 0) });
    fill(&mut form.key, "fixture-key");
    fill(&mut form.model, "first");
    assert_eq!(unsafe { online_add(2, &mut form) }, 2);
    let before = {
        let mut st = STATE.lock().unwrap();
        st.settings.input = 2;
        st.settings.paths[6] = 2;
        st.stats[2].tokens = 123;
        st.dirty = false;
        st.settings.clone()
    };
    // Both the hub copy button and Add load the original into a private form.
    assert!(unsafe { online_form(2, &mut form, 0) });
    assert_eq!(read(&form.key), "fixture-key");
    fill(&mut form.model, "second");
    assert!(!STATE.lock().unwrap().dirty);
    assert_eq!(unsafe { online_add(2, &mut form) }, 17);
    {
        let st = STATE.lock().unwrap();
        assert_eq!(st.settings.saved, [2, 17]);
        assert!(st.settings.profiles[2] == before.profiles[2]);
        assert_eq!(st.settings.profiles[17].model, "second");
        assert_eq!(st.settings.profiles[17].key, "fixture-key");
        assert_eq!(st.settings.changes(&before), Changes::default());
        assert_eq!(st.stats[2].tokens, 123);
    }
    // Editing a copy updates only that copy. Deletion frees its slot.
    fill(&mut form.model, "edited");
    assert!(unsafe { online_form(17, &mut form, 1) });
    assert_eq!(STATE.lock().unwrap().settings.profiles[17].model, "edited");
    assert_eq!(unsafe { online_add(17, &mut form) }, 18);
    online_remove(17);
    fill(&mut form.model, "third");
    assert_eq!(unsafe { online_add(18, &mut form) }, 17);
    let saved = std::mem::replace(&mut *STATE.lock().unwrap(), old);
    assert!(saved.settings.profiles[2] == before.profiles[2]);
    assert_eq!(saved.settings.profiles[18].model, "edited");
    assert_eq!(saved.settings.profiles[17].model, "third");
    assert!(saved.settings.valid());
}

#[test]
fn unchanged_keyless_connection_is_saved_once() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let old = std::mem::take(&mut *STATE.lock().unwrap());
    let mut form: Form = unsafe { std::mem::zeroed() };
    let ok = [0, 1, 1]
        .into_iter()
        .all(|action| unsafe { online_form(16, &mut form, action) });
    let saved = std::mem::replace(&mut *STATE.lock().unwrap(), old);
    assert!(ok && saved.dirty);
    assert_eq!(saved.settings.saved, vec![16]);
}

#[test]
fn editor_requests_online_only_on_explicit_actions() {
    unsafe extern "C" {
        fn st_check_online_draft(dialog: bool, edit: bool) -> bool;
    }
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let previous = ONLINE_OUT.swap(192, Relaxed);
    let ok = [false, true].into_iter().all(|dialog| {
        [false, true].into_iter().all(|edit| unsafe { st_check_online_draft(dialog, edit) })
    });
    ONLINE_OUT.store(previous, Relaxed);
    assert!(ok);
}

#[test]
#[ignore = "requires the embedded worker and a loopback endpoint"]
fn spanish_command_previews_locally_then_submits_only_the_provider_answer() {
    use crate::surfaces::{self, Reverse};
    unsafe extern "C" {
        fn st_check_spanish_draft(mode: i32, step: u32, page: i32, alternative: i32) -> i32;
    }
    let _lock = surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let mode = crate::view::MODES.iter().position(|m| m.0 == "es-ru").unwrap();
    let (profile, task) = endpoint("¿Dónde queda la autoescuela?", 200);
    let mut cfg = Settings { output: 10, local_backup: [false; 8], ..Default::default() };
    cfg.profiles[10] = profile;
    PATH_CONTEXT.with_borrow_mut(|c| *c = Some((cfg.into(), root.clone(), mode)));
    let previous = ONLINE_OUT.swap(64, Relaxed);
    let page = Page::Cp1257;
    surfaces::configure(256, page as u32);
    let (local, requests, replies) = crate::service::tests::ready_service(false);
    let mut back = Some(Reverse::shared(local));
    let mut router = crate::language::Router::default();
    let editor = |step| unsafe {
        st_check_spanish_draft(mode as i32, step, page as i32, Page::Cp1252 as i32)
    };
    assert_eq!(editor(0), 1);
    surfaces::tick(page, mode, None, &root, &mut back, &mut router);
    let body = "где находится автошкола?";
    assert_eq!(requests.try_recv().unwrap().0, body);
    assert!(back.as_mut().unwrap().inner().paths.is_empty());
    replies.send("¿Dónde está la autoescuela?".into()).unwrap();
    surfaces::tick(page, mode, None, &root, &mut back, &mut router);
    assert_eq!(editor(1), 1);
    let start = Instant::now();
    loop {
        surfaces::tick(page, mode, None, &root, &mut back, &mut router);
        let result = editor(2);
        if result != 0 {
            assert_eq!(result, 1);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(task.join().unwrap(), body);
    surfaces::configure(0, 0);
    ONLINE_OUT.store(previous, Relaxed);
    PATH_CONTEXT.with_borrow_mut(|c| *c = None);
}

#[test]
fn saving_unused_profile_keeps_the_active_route_and_usage() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let mut cfg = Settings {
        output: 10,
        ..Default::default()
    };
    let mut session = Session {
        object_text: false,
        cfg: cfg.clone(),
        checks: vec![],
        mode: 1,
    };
    cfg.profiles[3].model = "unused".into();
    let old = {
        let mut st = STATE.lock().unwrap();
        let old = std::mem::take(&mut *st);
        st.settings = cfg;
        st.dirty = true;
        st.stats[10].tokens = 123;
        old
    };
    let previous = ONLINE_OUT.load(Relaxed);
    let changes = session.tick(Path::new("."), 1);
    let updated = ONLINE_OUT.swap(previous, Relaxed);
    let saved = std::mem::replace(&mut *STATE.lock().unwrap(), old);
    PATH_CONTEXT.with(|c| *c.borrow_mut() = None);
    assert_eq!(changes, Changes::default());
    assert_eq!(updated, 192);
    assert_eq!(saved.stats[10].tokens, 123);
    assert_eq!(session.cfg.profiles[3].model, "unused");
}

#[test]
fn paths_inherit_types_and_keep_one_local_family() {
    let mut cfg = Settings::default();
    cfg.input = 16;
    cfg.output = 2;
    assert!((0..6).all(|p| cfg.selected(p) == 16));
    assert!((6..8).all(|p| cfg.selected(p) == 2));
    cfg.paths[1] = 0;
    cfg.paths[7] = 10;
    assert_eq!(cfg.selected(0), 16);
    assert_eq!(cfg.selected(1), 0);
    assert_eq!(cfg.selected(6), 2);
    assert_eq!(cfg.selected(7), 10);
    let copy = cfg.profiles[2].clone();
    cfg.profiles.push(copy);
    cfg.profiles[17].model = "second-model".into();
    cfg.saved = vec![2, 17];
    cfg.paths[7] = 17;
    assert!(cfg.valid());
    assert_eq!(cfg.local_backup, [true; 8]);
    cfg.local_backup.fill(false);
    let session = Session {
        object_text: false,
        cfg: cfg.clone(),
        checks: vec![],
        mode: 1,
    };
    assert!(!session.enabled(false));
    assert!(session.enabled(true));
    assert!(session.owner(true) == Owner::Installed);
    cfg.local_backup[6] = true;
    let session = Session {
        object_text: false,
        cfg,
        checks: vec![],
        mode: 1,
    };
    assert!(!session.enabled(true));
}

#[test]
fn object_text_migrates_as_an_independent_incoming_route() {
    let mut legacy = serde_json::to_value(Settings::default()).unwrap();
    legacy.as_object_mut().unwrap().remove("object_text");
    legacy["input"] = 10.into();
    legacy["output"] = 2.into();
    legacy["paths"][3] = 16.into();
    let cfg: Settings = serde_json::from_value(legacy).unwrap();
    assert!(cfg.valid());
    assert_eq!(cfg.selected(OBJECT_TEXT), 10);
    assert_eq!(cfg.selected(3), 16);
    assert_eq!(cfg.selected(7), 2);
    assert!(cfg.object_text.local_backup);

    let mut next = cfg.clone();
    next.object_text = ObjectRoute { provider: 0, local_backup: false };
    let changed = cfg.changes(&next);
    assert_eq!(changed, Changes(256));
    assert!(changed.incoming() && !changed.outgoing());
    let saved = serde_json::to_value(&next).unwrap();
    assert_eq!(saved["paths"].as_array().unwrap().len(), 8);
    assert_eq!(saved["local_backup"].as_array().unwrap().len(), 8);
    let mut cfg: Settings = serde_json::from_value(saved).unwrap();
    assert_eq!(cfg.path(OBJECT_TEXT), (0, false));
    cfg.local_backup.fill(false);
    let mut session = Session { object_text: false, cfg, checks: vec![], mode: 1 };
    assert!(session.owner(false) == Owner::Network);
    session.set_object_text(true);
    assert_eq!(session.local_paths(), Changes(256));
    assert!(session.owner(false) == Owner::Cpu);
    assert!(session.enabled(true));
    session.cfg.object_text.provider = 15;
    assert!(!session.cfg.valid());
    session.cfg.object_text.provider = 100;
    assert!(!session.cfg.valid());
}

#[test]
fn object_provider_round_trips_through_the_menu_and_can_be_removed() {
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let old = std::mem::take(&mut *STATE.lock().unwrap());
    let mut hub: Hub = unsafe { std::mem::zeroed() };
    assert!(unsafe { online_hub(&mut hub, false) });
    hub.path[OBJECT_TEXT] = 10;
    hub.backup[OBJECT_TEXT] = 0;
    hub.path[7] = 2;
    assert!(unsafe { online_hub(&mut hub, true) });
    let mut copy: Hub = unsafe { std::mem::zeroed() };
    assert!(unsafe { online_hub(&mut copy, false) });
    online_remove(10);
    let shown = std::mem::replace(&mut *STATE.lock().unwrap(), old);
    assert_eq!(copy.path, hub.path);
    assert_eq!(copy.backup, hub.backup);
    assert_eq!(shown.settings.path(OBJECT_TEXT), (usize::MAX, false));
    assert_eq!(shown.settings.path(7), (2, true));
}

#[test]
fn old_gpu_setting_keeps_cpu_and_online_routes() {
    let mut saved = serde_json::to_value(Settings::default()).unwrap();
    saved["local_gpu"] = true.into();
    saved["output"] = 2.into();
    saved["local_backup"][6] = false.into();
    saved["local_backup"][7] = false.into();
    let cfg: Settings = serde_json::from_value(saved).unwrap();
    assert!(cfg.valid());
    let session = Session { object_text: false, cfg, checks: vec![], mode: 1 };
    assert!(session.owner(false) == Owner::Cpu);
    assert!(session.owner(true) == Owner::Installed);
    assert_eq!(session.cfg.selected(6), 2);
}

#[test]
#[ignore = "requires the embedded worker and installed models"]
fn per_path_api_and_local_fallback() {
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            PATH_CONTEXT.with(|c| *c.borrow_mut() = None)
        }
    }
    let _clear = Clear;
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let (profile, task) = endpoint("Привет", 200);
    let mut cfg = Settings::default();
    cfg.profiles[10] = profile;
    cfg.paths[0] = 10;
    PATH_CONTEXT.with(|c| *c.borrow_mut() = Some((std::rc::Rc::new(cfg.clone()), root.clone(), 1)));
    let mut local = Service::installed(root.clone(), "en-ru").unwrap();
    // A selected remote provider must receive the per-message language too.
    {
        let doc = Document::new("¿Dónde está la estación de tren más cercana?".as_bytes(), Page::Utf8, &[]).unwrap();
        let mut router = crate::language::Router::default();
        let mut owner = alternate(&root, "en-ru", true).unwrap();
        owner.hub_owner = true;
        let worker = router.select(&root, 1, &doc, Some(&mut owner)).unwrap();
        prepare_path(worker, 1);
        assert_eq!(worker.paths[&1].languages, ("es", "ru"));
        assert_eq!(owner.languages, ("en", "ru"));
    }
    let mut original = chat_row("Hello");
    original.prefix.clear();
    let doc = Document::new(&original.body, Page::Utf8, &[]).unwrap();
    let began = Instant::now();
    loop {
        assert!(began.elapsed() < Duration::from_secs(20));
        assert!(local.poll());
        let revision = local.revision;
        let result = render(&doc, &mut local, 1, false);
        if let Some(text) = result.tagged(0xffffff) {
            assert_eq!(text, "Привет");
            break;
        }
        while local.revision == revision {
            assert!(local.poll() && began.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(task.join().unwrap(), "Hello");
    assert_eq!(local.paths.len(), 1);
    // The test server has already stopped. Replaying a sibling change or
    // switching fallback must still return the previous answer immediately.
    let mut next = cfg.clone();
    next.local_backup[0] = false;
    next.paths[1] = 16;
    let mask = cfg.changes(&next).0;
    assert_eq!(mask, 2);
    local.invalidate_paths(mask);
    PATH_CONTEXT.with(|c| *c.borrow_mut() = Some((std::rc::Rc::new(next), root.clone(), 1)));
    assert_eq!(
        render(&doc, &mut local, 1, false)
            .tagged(0xffffff)
            .as_deref(),
        Some("Привет")
    );
    let (profile, task) = endpoint("ignored", 500);
    cfg.profiles[10] = profile;
    cfg.local_backup[0] = true;
    PATH_CONTEXT.with(|c| *c.borrow_mut() = Some((std::rc::Rc::new(cfg), root.clone(), 1)));
    local.invalidate_paths(1);
    let result = translate(&mut local, "Where is the airport?", false).unwrap();
    assert!(result.contains("аэропорт"));
    assert_eq!(task.join().unwrap(), "Where is the airport?");
    let doc = Document::new(b"Where is the airport?", Page::Utf8, &[]).unwrap();
    for _ in 0..1000 {
        assert!(local.poll());
        if let Some(text) = render(&doc, &mut local, 2, false).tagged(0xffffff) {
            assert!(text.contains("аэропорт"));
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!local.paths.contains_key(&2));

    // Object text can override a cached local answer without changing other routes.
    let (profile, task) = endpoint("Как добраться до аэропорта?", 200);
    let mut cfg = Settings::default();
    cfg.profiles[10] = profile;
    cfg.object_text = ObjectRoute { provider: 10, local_backup: false };
    PATH_CONTEXT.with(|c| *c.borrow_mut() = Some((std::rc::Rc::new(cfg), root.clone(), 1)));
    let began = Instant::now();
    loop {
        assert!(local.poll() && began.elapsed() < Duration::from_secs(20));
        if let Some(text) = render(&doc, &mut local, 256, false).tagged(0xffffff) {
            assert_eq!(text, "Как добраться до аэропорта?");
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(task.join().unwrap(), "Where is the airport?");
    local.invalidate_paths(256);
    assert!(!local.paths.contains_key(&256));
    assert!(render(&doc, &mut local, 2, false).tagged(0xffffff).unwrap().contains("аэропорт"));

    // A typing pause must never reach the provider, even after a previous final.
    for source in [64, 128] {
        let (profile, listener) = local_profile();
        let task = std::thread::spawn(move || {
            respond_input(&listener, 200, serde_json::json!({"translation":"Нужно 2 билета"}))
        });
        let mut cfg = Settings { output: 10, local_backup: [false; 8], ..Default::default() };
        cfg.profiles[10] = profile;
        PATH_CONTEXT.with(|c| *c.borrow_mut() = Some((std::rc::Rc::new(cfg), root.clone(), 1)));
        let began = Instant::now();
        loop {
            assert!(local.poll() && began.elapsed() < Duration::from_secs(20));
            match crate::pipeline::local_draft(&doc, &mut local, source) {
                Output::Pending | Output::Preview(_) => std::thread::sleep(Duration::from_millis(5)),
                output => {
                    assert!(output.tagged(0xffffff).unwrap().contains("аэропорт"));
                    break;
                }
            }
        }
        assert!(!local.paths.contains_key(&source));
        // The earlier display translation was in Russian. The reply must still
        // use the original client row, including numbers in adjacent messages.
        let mut rows = ["old", "one", "{00FF00}$1,250 at 14:30", "123", "/help", "five", "six"].map(chat_row);
        rows[1] = original.clone();
        rows[2].prefix = b"Kim:".to_vec();
        update_chat_history(&rows, Page::Utf8);
        let final_doc = Document::new(b"Need 2 tickets", Page::Utf8, &[]).unwrap();
        loop {
            assert!(local.poll() && began.elapsed() < Duration::from_secs(20));
            if let Some(text) = render(&final_doc, &mut local, source, true).tagged(0xffffff) {
                assert_eq!(text, "Нужно 2 билета");
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let input = task.join().unwrap();
        assert_eq!(input["target"], "Need 2 tickets");
        let refs = input["context"]["references"].as_array().unwrap();
        assert_eq!(refs[1], serde_json::json!({"text":"Hello"}));
        assert_eq!(refs[2], serde_json::json!({"text":"$1,250 at 14:30","prefix":"Kim"}));
        assert_eq!(refs.iter().map(|r| r["text"].as_str().unwrap()).collect::<Vec<_>>(),
            ["old", "Hello", "$1,250 at 14:30", "123", "/help", "five", "six"]);
        update_chat_history(&[], Page::Utf8);
        assert!(crate::pipeline::local_draft(&doc, &mut local, source)
            .tagged(0xffffff).unwrap().contains("аэропорт"));
    }
}

#[test]
#[ignore = "requires the embedded worker and a loopback endpoint"]
fn grid_screen_online_preserves_caption_ownership() {
    use serde_json::json;
    let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap())
        .join(format!("online-grid-{}", std::process::id()));
    let (profile, listener) = local_profile();
    listener.set_nonblocking(true).unwrap();
    let (stop, term) = std::sync::mpsc::channel::<()>();
    let task = std::thread::spawn(move || {
        let start = Instant::now();
        let mut count = 0;
        while term.try_recv().is_err() && start.elapsed() < Duration::from_secs(30) {
            let Ok((sock, _)) = listener.accept() else {
                if term.recv_timeout(Duration::from_millis(8)).is_ok() {
                    break;
                }
                continue;
            };
            sock.set_nonblocking(false).unwrap();
            let (mut socket, body) = read_request(sock);
            let input: serde_json::Value =
                serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
            let target = &input["target"];
            use crate::gta::grid_tests::reply;
            let content = if let Some(entries) = target.as_array() {
                count += entries.len();
                // Deliberately return the fields in reverse order.
                let fields = entries
                    .iter()
                    .rev()
                    .map(|value| {
                        let source = value["text"].as_str().unwrap();
                        json!({"id": value["id"], "translation": reply(source)})
                    })
                    .collect::<Vec<_>>();
                json!({"translations": fields})
            } else {
                count += 1;
                json!({"translation": reply(target.as_str().unwrap())})
            };
            let data=json!({"choices":[{"finish_reason":"stop","message":{"content":content.to_string()}}]}).to_string();
            write!(socket,"HTTP/1.1 200 Test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",data.len(),data).unwrap();
        }
        count
    });
    let route = Route {
        profile,
        pair: "es-ru".into(),
        fallback: None,
        probe: false,
        catalog: false,
        cpu: false,
    };
    let mut service = Service::network(root.clone(), "es-ru", route).unwrap();
    service.remote = Some(10);
    service.selected = 16;
    crate::gta::grid_tests::check_grid(root, service, true);
    let _ = stop.send(());
    assert!(task.join().unwrap() >= 16);
}

#[test]
#[ignore = "optional real loopback chat-completion server and a Direct3D 9 device"]
fn signed_page_online_worker_and_dx9() {
    let Some(endpoint) = std::env::var_os("SAMP_TEST_PAGE_LLM_PORT") else {
        println!("Optional live page check requires SAMP_TEST_PAGE_LLM_PORT");
        return;
    };
    let _guard = crate::service::MODEL_FIXTURE.lock().unwrap();
    let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/preview")
        .join(format!("page-llm-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let mut profile = crate::contract::Profile::preset(10);
    let port = endpoint.to_str().unwrap().parse::<u16>().unwrap();
    profile.url = format!("http://127.0.0.1:{port}/v1");
    profile.model = "test-local".into();
    let mut settings = Settings::default();
    settings.saved.push(10);
    settings.paths[4] = 10;
    settings.local_backup[4] = false;
    settings.profiles[10] = profile;
    assert!(settings.valid());
    // Export this fresh, keyless test profile for an optional loopback scene.
    // No installed settings, credentials or application data are accessed.
    let saved = SavedSettings::from_settings(settings);
    let sealed = protect(&serde_json::to_vec(&saved).unwrap(), true).unwrap();
    preferences::save(&root.join("online-v1.dpapi"), &serde_json::to_string(&sealed).unwrap()).unwrap();
    let old = std::mem::take(&mut *STATE.lock().unwrap());
    let session = Session::new(Some(&root));
    *STATE.lock().unwrap() = old;
    let id = session.cfg.selected(4);
    assert_eq!(id, 10);
    assert_eq!(session.cfg.path(4), (10, false));
    let route = session.cfg.route(id, "es-ru", false);
    assert!(route.fallback.is_none() && !route.cpu);
    let mut service = Service::network(root.clone(), "es-ru", route).unwrap();
    service.remote = Some(id);
    service.selected = 16;
    crate::gta::page_tests::render_page(root, service, "online");
}
