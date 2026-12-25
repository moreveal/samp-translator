use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
#[ignore = "requires SAMP_TEST_ROOT with offline ru-en fixtures"]
fn simultaneous_import_then_reuse_without_legacy() {
    let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
    let old = root.join("models");
    let sandbox = root.join(format!("model-share-{}-тест", std::process::id()));
    std::fs::create_dir(&sandbox).unwrap();
    let shared = sandbox.join("models");
    let run = |source: Option<&Path>| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_samp-worker"));
        cmd.arg(&shared).args(["ru-en", "offline"]);
        if let Some(dir) = source {
            cmd.arg("--import-models").arg(dir);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.take().unwrap(), "Где аэропорт?").unwrap();
        child
    };
    let a = run(Some(&old));
    let b = run(Some(&old));
    let check = |child: std::process::Child| {
        let result = child.wait_with_output().unwrap();
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success() && text.starts_with("READY") && text.contains("airport"),
            "{text}"
        );
        text
    };
    assert_eq!(check(a), check(b));
    let model = shared.join("ru-en/model.ruen.intgemm.alphas.bin");
    let mtime = || model.metadata().unwrap().modified().unwrap();
    let before = mtime();
    check(run(None));
    assert_eq!(before, mtime());
    std::fs::write(&model, "broken").unwrap();
    check(run(Some(&old)));
    assert_eq!(model.metadata().unwrap().len(), 31561787);
    assert!(!shared.join("ru-en/lex.50.50.ruen.s2t.bin").exists());
    for name in [
        "model.ruen.intgemm.alphas.bin",
        "vocab.ruen.spm",
        ".install.lock",
    ] {
        std::fs::remove_file(shared.join("ru-en").join(name)).unwrap();
    }
    for path in [shared.join("ru-en"), shared, sandbox] {
        std::fs::remove_dir(path).unwrap();
    }
}
