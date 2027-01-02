use std::{collections::BTreeSet, env, fmt::Write, fs, path::PathBuf};
#[path = "../languages.rs"]
mod languages;

fn routes(out: &std::path::Path) {
    println!("cargo:rerun-if-changed=../worker/models.txt");
    println!("cargo:rerun-if-changed=../languages.rs");
    let codes = languages::LANGUAGES.map(|(code, _)| code);
    let english = languages::LANGUAGES.map(|(_, name)| format!("{name:?}"));
    fs::write(out.join("english_languages.inc"), english.join(", ")).unwrap();
    let bytes = |pair: String| -> u64 {
        if pair == "en-en" {
            return 0;
        }
        let sizes: Vec<_> = include_str!("../worker/models.txt")
            .lines()
            .filter(|l| l.split_whitespace().next() == Some(&pair))
            .map(|l| l.split_whitespace().nth(5).unwrap().parse::<u64>().unwrap())
            .collect();
        assert_eq!(sizes.len(), if pair == "en-zh" { 3 } else { 2 }, "{pair}");
        sizes.iter().sum()
    };
    // Persisted alpha.2 indices must remain stable.
    let mut pairs = vec![(0, 1), (1, 0), (13, 0), (13, 1)];
    // Append new directions after all legacy routes.
    for count in [14, codes.len()] {
        for a in 0..count {
            for b in 0..count {
                if a != b && !pairs.contains(&(a, b)) {
                    pairs.push((a, b));
                }
            }
        }
    }
    assert!(pairs.len() < 512);
    let mut rust = String::from("pub const MODES:&[(&str, &str)]=&[(\"\",\"\"),");
    let mut cpp = format!("constexpr int languageCount = {};\n", codes.len())
        + "constexpr struct Route {int src,dst,mib;} routes[]={{0,1,0},";
    for &(a, b) in &pairs {
        let (x, y) = (codes[a], codes[b]);
        let mib = (bytes(format!("{x}-en")) + bytes(format!("en-{y}"))).div_ceil(1048576);
        let rev = if pairs.contains(&(b, a)) {
            format!("{y}-{x}")
        } else {
            String::new()
        };
        rust.push_str(&format!("(\"{x}-{y}\",\"{rev}\"),"));
        cpp.push_str(&format!("{{{a},{b},{mib}}},"));
    }
    fs::write(out.join("routes.rs"), rust + "];").unwrap();
    cpp.push_str("};\nconstexpr const char *codes[] = {");
    for code in codes {
        cpp.push_str(&format!("{:?},", code.to_ascii_uppercase()));
    }
    fs::write(out.join("routes.h"), cpp + "};").unwrap();
}

fn menu_han_ranges(out: &std::path::Path) {
    // Keep the menu atlas in sync with its authored text, including CJK punctuation.
    let glyphs: BTreeSet<_> = [
        include_str!("native/menu/ui.cpp"),
        include_str!("native/menu/models.inl"),
        include_str!("native/menu/online.inl"),
        include_str!("native/menu/dictionary.inl"),
        include_str!("native/menu/cache.inl"),
    ]
    .into_iter()
    .flat_map(str::chars)
    .filter(|ch| matches!(ch, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'))
    .collect();
    let mut ranges = String::from("constexpr ImWchar menuHanRanges[] = {\n");
    for ch in glyphs {
        let code = u32::from(ch);
        writeln!(ranges, "    0x{code:04x}, 0x{code:04x},").unwrap();
    }
    fs::write(out.join("menu_han.h"), ranges + "    0};\n").unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=assets/lid.176.ftz");
    assert_eq!(
        format!("{:x}", Sha256::digest(fs::read("assets/lid.176.ftz").unwrap())),
        "8f3472cfe8738a7b6099e8e999c3cbfae0dcd15696aac7d7738a8039db603e83",
        "Restore the bundled fastText language identification model"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    routes(&out);
    println!("cargo:rerun-if-changed=native");
    if env::var("CARGO_CFG_TARGET_ARCH").unwrap() == "x86" {
        menu_han_ranges(&out);
        println!("cargo:rerun-if-changed=../../third_party/samp-unicode-renderer/native");
        let imgui = PathBuf::from("../../third_party/imgui");
        let backends = imgui.join("backends");
        assert!(
            imgui.join("imgui.cpp").is_file() && backends.join("imgui_impl_dx9.cpp").is_file(),
            "Dear ImGui is missing. Run git submodule update --init --depth 1 third_party/imgui from the repository root."
        );
        println!("cargo:rerun-if-changed={}", imgui.display());
        verify_clients();
        let mut build = cc::Build::new();
        build
            .cpp(true)
            .include(&imgui)
            .include(&backends)
            .include("../../third_party/samp-unicode-renderer/native")
            .include(&out)
            .flag("/std:c++17")
            .flag("/utf-8")
            .flag("/EHsc")
            .flag("/Os")
            .define("IMGUI_DISABLE_DEMO_WINDOWS", None)
            .define("IMGUI_DISABLE_DEBUG_TOOLS", None)
            .define("IMGUI_DISABLE_OBSOLETE_FUNCTIONS", None);
        for f in ["imgui", "imgui_draw", "imgui_widgets", "imgui_tables"] {
            build.file(imgui.join(format!("{f}.cpp")));
        }
        build
            .file(backends.join("imgui_impl_dx9.cpp"))
            .file("native/display/chat.cpp")
            .file("native/editor/input.cpp")
            .file("native/fixture/demo.cpp")
            .file("native/menu/ui.cpp")
            .compile("translator_ui");
        println!("cargo:rustc-link-lib=d3d9");
    }
    println!("cargo:rerun-if-env-changed=SAMP_WORKER");
    let packed = if let Some(path) = env::var_os("SAMP_WORKER") {
        println!("cargo:rerun-if-changed={}", path.to_string_lossy());
        miniz_oxide::deflate::compress_to_vec(&fs::read(path).unwrap(), 9)
    } else {
        println!(
            "cargo:warning=No translation runtime embedded. Use build-preview.ps1 for distribution."
        );
        Vec::new()
    };
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("worker.bin"),
        packed,
    )
    .unwrap();
}
#[path = "src/game/profiles.rs"]
mod profiles;
use sha2::{Digest, Sha256};
fn verify_clients() {
    println!("cargo:rerun-if-changed=src/game/profiles.rs");
    println!("cargo:rerun-if-env-changed=SAMP_CLIENTS");
    let dir = env::var_os("SAMP_CLIENTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../../target/clients"));
    let dir = dir
        .canonicalize()
        .expect("Set SAMP_CLIENTS to a folder containing R1/R2/R3/R4/R5/DL subdirectories");
    let mut images = Vec::new();
    let mut signatures = String::from("const SITES: [&[(usize, u8)]; 26] = [");
    for p in &profiles::PROFILES {
        let path = dir.join(p.id).join("samp.dll");
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(&path)
            .unwrap_or_else(|_| panic!("Missing {} client at {}", p.id, path.display()));
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            p.sha256,
            "Unverified {} image",
            p.id
        );
        let u32at = |n: usize| u32::from_le_bytes(bytes[n..n + 4].try_into().unwrap()) as usize;
        let pe = u32at(60);
        let mut code = Vec::new();
        let mut data = Vec::new();
        for n in 0..(u32at(pe + 4) >> 16) {
            let h = pe + 24 + (u32at(pe + 20) & 65535) + n * 40;
            let (start, size, file, flags) =
                (u32at(h + 12), u32at(h + 16), u32at(h + 20), u32at(h + 36));
            if flags & 0x20000000 != 0 && size > 0 {
                code.push((start, bytes[file..file + size].to_vec()));
            }
            if flags & 0x80000000 != 0 {
                data.push(start..start + u32at(h + 8));
            }
        }
        // Keep the live network pointer within the range accepted by outgoing_rpc.inl.
        assert!(p.rpc_offset <= 969);
        let s = p.screen;
        assert!(matches!(s.line, 32 | 33), "{} menu field size", p.id);
        for site in [
            s.pool, s.draw, s.print, s.menu, s.lookup, s.lookup_call, s.show, s.args,
            p.dxut.0, p.dxut.0 - p.dxut.1,
        ] {
            assert!(
                code.iter().any(|(start, bytes)| site.wrapping_sub(*start) < bytes.len()),
                "{} code site {site:x}",
                p.id
            );
        }
        for g in p.globals.into_iter().chain([p.net.0, s.slot]) {
            assert!(
                data.iter().any(|r| r.contains(&g) && r.contains(&(g + 3))),
                "{} global {g:x}",
                p.id
            );
        }
        images.push(code);
    }
    // Derive a common masked signature from the independently pinned
    // fixture layouts. Keep only bytes shared by all clients. Never guess at runtime.
    let site = |p: &profiles::Profile, index: usize| {
        let s = p.screen;
        match index {
            0..20 => p.methods[index],
            20 => s.pool,
            21 => s.menu,
            22 => s.lookup,
            23 => s.lookup_call,
            24 => s.args,
            25 => p.dxut.0,
            _ => unreachable!(),
        }
    };
    for index in 0..26 {
        let entries: Vec<_> = images
            .iter()
            .zip(&profiles::PROFILES)
            .map(|(sections, p)| {
                let addr = site(p, index);
                sections
                    .iter()
                    .find_map(|(start, b)| {
                        let k = addr.checked_sub(*start)?;
                        b.get(k..k + 96)
                    })
                    .expect("method outside executable section")
            })
            .collect();
        let mask: Vec<_> = (0..96)
            // Relative targets and HUD storage are verified separately.
            .filter(|&i| !matches!((index, i), (20, 34..=37) | (23, 1..=4) | (24, 8..=11)))
            .filter(|&i| entries.iter().all(|e| e[i] == entries[0][i]))
            .collect();
        let pattern: Vec<_> = mask.iter().map(|&i|(i,entries[0][i])).collect();
        signatures.push_str(&format!("&{pattern:?},"));
        assert!(mask.len() >= 32, "Insufficient common signature at {index}");
        assert_eq!(mask[0], 0);
        // Two DXUT wrappers share a prologue. Resolve their GetFont call at runtime.
        if index == 25 {
            continue;
        }
        for (sections, p) in images.iter().zip(&profiles::PROFILES) {
            let mut found = Vec::new();
            for (start, bytes) in sections {
                for (offset, block) in bytes.windows(96).enumerate() {
                    if block[mask[0]] == entries[0][mask[0]]
                        && mask.iter().all(|&i| block[i] == entries[0][i])
                    {
                        found.push(start + offset);
                    }
                }
            }
            assert_eq!(
                found,
                [site(p, index)],
                "{} signature {index} is missing, ambiguous or moved",
                p.id
            );
        }
    }
    signatures.push_str("];");
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("interfaces.rs"),signatures).unwrap();
}
