//! Identify a client by the interfaces we use, never its launcher or file digest.
use crate::profiles::{PROFILES, Profile};
include!(concat!(env!("OUT_DIR"), "/interfaces.rs"));

struct Section {
    start: usize,
    size: usize,
    offset: usize,
    raw: usize,
    flags: usize,
}

fn number(bytes: &[u8], offset: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(offset..)?.get(..4)?.try_into().ok()?) as usize)
}

fn sections(bytes: &[u8]) -> Option<(usize, Vec<Section>)> {
    if !bytes.starts_with(b"MZ") {
        return None;
    }
    let pe = bytes.get(number(bytes, 60)?..)?;
    if !pe.starts_with(b"PE\0\0\x4c\x01") || number(pe, 24)? & 0xffff != 0x10b {
        return None;
    }
    let count = number(pe, 4)? >> 16;
    let offset = 24 + (number(pe, 20)? & 0xffff);
    let image_size = number(pe, 80)?;
    if !(1..=96).contains(&count) || offset < 96 {
        return None;
    }
    let mut sections = Vec::new();
    let mut previous_end = 0;
    for header in pe.get(offset..offset + count * 40)?.as_chunks::<40>().0 {
        let section = Section {
            start: number(header, 12)?,
            size: number(header, 8)?,
            offset: number(header, 20)?,
            raw: number(header, 16)?,
            flags: number(header, 36)?,
        };
        if section.start < previous_end || section.offset.checked_add(section.raw)? > bytes.len() {
            return None;
        }
        previous_end = section.start.checked_add(section.size)?;
        if previous_end > image_size {
            return None;
        }
        sections.push(section);
    }
    Some((number(pe, 40)?, sections))
}

fn code_offset(sections: &[Section], rva: usize) -> Option<usize> {
    sections.iter().find_map(|s| {
        let offset = rva.checked_sub(s.start)?;
        (s.flags & 0x20000000 != 0 && offset.checked_add(96)? <= s.raw.min(s.size))
            .then(|| s.offset + offset)
    })
}

fn resolve(bytes: &[u8], sections: &[Section], mut p: Profile) -> Option<Profile> {
    for address in p.globals.into_iter().chain([p.net.0]) {
        if !sections.iter().any(|s| {
            s.flags & 0x80000000 != 0 && address >= s.start && address + 4 <= s.start + s.size
        }) {
            return None;
        }
    }
    for (rva, pattern) in p.methods.iter_mut().zip(METHODS) {
        let matches = code_offset(sections, *rva)
            .is_some_and(|start| pattern.iter().all(|&(i, value)| bytes[start + i] == value));
        if !matches {
            *rva = 0;
        }
    }
    let m = &mut p.methods;
    // Require a frame path, resource lifecycle and cursor control. Optional
    // callbacks can be missing without disabling unrelated surfaces.
    if m[2] == 0 || m[11] == 0 || (m[1] == 0 && m[10] == 0) {
        return None;
    }
    if m[14..18].contains(&0) {
        m[7..10].fill(0);
    }
    Some(p)
}

pub(crate) fn identify(bytes: &[u8]) -> Option<Profile> {
    let (entry, sections) = sections(bytes)?;
    let mut result = None;
    // Prefer inspecting the entry-point candidate first, but never let a
    // changed or coincident entry point authorize an incompatible layout.
    let mut order = std::array::from_fn::<_, { PROFILES.len() }, _>(|i| i);
    if let Some(i) = ENTRY_POINTS.iter().position(|&v| v == entry) {
        order.swap(0, i);
    }
    for index in order {
        if let Some(p) = resolve(bytes, &sections, PROFILES[index]) {
            if result.is_some() {
                return None;
            }
            result = Some(p);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn client_capabilities() {
        let root = std::env::var_os("SAMP_CLIENTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| "../../target/clients".into());
        for p in PROFILES {
            let mut bytes = std::fs::read(root.join(p.id).join("samp.dll")).unwrap();
            let (_, sections) = sections(&bytes).unwrap();
            assert_eq!(identify(&bytes).unwrap().methods, p.methods);
            let pe = number(&bytes, 60).unwrap();
            bytes[pe + 88] ^= 1;
            bytes[pe + 40] ^= 1;
            assert_eq!(identify(&bytes).unwrap().id, p.id);
            let change = |id: usize, data: &mut [u8]| {
                let offset = code_offset(&sections, p.methods[id]).unwrap();
                data[offset + METHODS[id][0].0] ^= 1;
            };
            change(4, &mut bytes);
            let partial = identify(&bytes).unwrap();
            assert_eq!(partial.methods[4], 0);
            assert_eq!(partial.methods[3], p.methods[3]);
            change(15, &mut bytes);
            assert_eq!(identify(&bytes).unwrap().methods[7..10], [0; 3]);
            change(2, &mut bytes);
            assert!(identify(&bytes).is_none());
            for n in [0, 1, 63, 128, 512, bytes.len() / 2] {
                assert!(identify(&bytes[..n]).is_none());
            }
        }
    }
    #[test]
    #[ignore = "optional read-only client image"]
    fn additional_image() {
        let Some(path) = std::env::var_os("SAMP_TEST_IMAGE") else {
            return;
        };
        let p = identify(&std::fs::read(path).unwrap()).unwrap();
        println!(
            "{} matched {} methods",
            p.id,
            p.methods.iter().filter(|&&m| m != 0).count()
        );
        assert!(!p.methods.contains(&0));
    }
}
