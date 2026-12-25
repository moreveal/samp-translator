fn main() {
    println!("cargo:rerun-if-env-changed=SAMP_BRIDGE");
    let bytes = std::env::var_os("SAMP_BRIDGE")
        .map(|path| {
            println!(
                "cargo:rerun-if-changed={}",
                std::path::Path::new(&path).display()
            );
            std::fs::read(path).unwrap()
        })
        .unwrap_or_default();
    std::fs::write(
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("bridge.dll"),
        bytes,
    )
    .unwrap();
}
