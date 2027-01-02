//! Test-only PC GXT, TXD and DAT input. Production only sees CFont's live sheet.
fn resource(id: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in id {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn sheet(root: &std::path::Path) -> Vec<u8> {
    let dat = std::fs::read(root.join("data/fonts.dat")).unwrap();
    let clean = String::from_utf8_lossy(&dat)
        .lines()
        .map(|s| s.split('#').next().unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    let font = clean.split("[FONT_ID]").nth(2).unwrap();
    let after = |tag: &str| font.split_once(tag).unwrap().1.split_whitespace();
    let mut out: Vec<u8> = after("[PROP]")
        .take(208)
        .map(|v| v.parse().unwrap())
        .collect();
    for tag in ["[REPLACEMENT_SPACE_CHAR]", "[UNPROP]"] {
        out.push(after(tag).next().unwrap().parse().unwrap());
    }
    let txd = std::fs::read(root.join("models/fonts.txd")).unwrap();
    let start = txd.windows(6).position(|s| s == b"font1\0").unwrap() + 64;
    let size = u32_at(&txd, start + 16) as usize;
    let codec = &txd[start + 4..start + 8];
    assert!(matches!(codec, b"DXT2" | b"DXT3" | b"DXT5"));
    let dims = u32_at(&txd, start + 8) as usize;
    let (w, h) = (dims & 65535, dims >> 16);
    assert!(w % 4 == 0 && h % 4 == 0 && w * h == size);
    out.extend_from_slice(&txd[start + 8..start + 12]);
    out.extend_from_slice(codec);
    out.extend_from_slice(&txd[start + 20..start + 20 + size]);
    assert_eq!(out.len(), 218 + size);
    out
}

pub(super) fn exercise_tables(mut visit: impl FnMut(usize, [Vec<u8>; 5], &[u8])) {
    let Some(paths) = std::env::var_os("SAMP_TEST_GXTS") else {
        return;
    };
    for (index, path) in std::env::split_paths(&paths).enumerate() {
        let disk = std::fs::read(&path).unwrap();
        let start = disk.windows(4).position(|s| s == b"TKEY").unwrap();
        let n = u32_at(&disk, start + 4) as usize;
        let keys = &disk[start + 8..start + 8 + n];
        let at = start + 8 + n;
        assert_eq!(&disk[at..at + 4], b"TDAT");
        let data = &disk[at + 8..at + 8 + u32_at(&disk, at + 4) as usize];
        let caps = [b"FEC_UPA", b"FEC_DWA", b"FEC_LFA", b"FEC_RFA", b"FEC_LSF"].map(|id| {
            let entry = keys
                .chunks_exact(8)
                .find(|e| u32_at(e, 4) == resource(id))
                .unwrap();
            let label = &data[u32_at(entry, 0) as usize..];
            let end = label.iter().position(|&b| b == 0).unwrap();
            assert!((1..128).contains(&end));
            label[..end].to_vec()
        });
        visit(
            index,
            caps,
            &sheet(path.parent().unwrap().parent().unwrap()),
        );
    }
}

#[test]
fn duplicate_invalid_and_numbered_bindings() {
    unsafe extern "C" {
        fn st_check_binding_cells() -> bool;
    }
    assert!(unsafe { st_check_binding_cells() });
}

#[test]
fn local_button_tables() {
    exercise_tables(|_, caps, sheet| {
        assert!(caps.iter().flatten().all(|&b| b >= 32));
        assert!(sheet[..208].iter().any(|&width| width > 0));
    });
}
