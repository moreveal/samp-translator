use std::io::Write;
use std::process::{Command, Stdio};

#[test]
#[ignore = "downloads missing Firefox packages into SAMP_TEST_ROOT/models"]
fn translation_scripts_and_split_vocabulary() {
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap()).join("models");
    let run = |pair: &str, input: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_samp-worker"))
            .arg(&root)
            .arg(pair)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
        let reply = child.wait_with_output().unwrap();
        assert!(reply.status.success(), "{pair}");
        let text = String::from_utf8(reply.stdout).unwrap();
        text.split_once("READY\n").unwrap().1.to_owned()
    };
    for (lang, expected, source) in [
        ("zh", "火车站", "火车站在哪里？"),
        ("ar", "محطة", "أين محطة القطار؟"),
        ("he", "תחנת", "איפה תחנת הרכבת?"),
        ("sr", "železnička", "Gde je železnička stanica?"),
    ] {
        let result = run(
            &format!("en-{lang}"),
            "\tWhere is the nearest train station?\n\x1eWhere is the nearest\x1f train station?",
        );
        let mut lines = result.lines().filter(|s| !s.starts_with('\t'));
        let plain = lines.next().unwrap();
        assert!(plain.contains(expected), "{lang}: {plain}");
        let styled: String = lines
            .next()
            .unwrap()
            .split('\x1f')
            .map(|part| part.split_once(':').unwrap().1)
            .collect();
        assert_eq!(styled, plain);
        if lang == "sr" {
            assert!(!result.contains(|c| ('\u{400}'..='\u{4ff}').contains(&c)));
        }
        let english = run(&format!("{lang}-en"), source);
        assert!(english.contains("station"), "{lang}: {english}");
    }
}
