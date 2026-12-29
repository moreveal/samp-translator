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

fn headers(bytes: &[u8]) -> Option<(usize, Vec<Section>)> {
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
        if section.start < previous_end {
            return None;
        }
        previous_end = section.start.checked_add(section.size)?;
        if previous_end > image_size {
            return None;
        }
        sections.push(section);
    }
    Some((number(pe, 52)?, sections))
}

fn sections(bytes: &[u8]) -> Option<(usize, Vec<Section>)> {
    let (base, sections) = headers(bytes)?;
    for s in &sections {
        if s.offset.checked_add(s.raw)? > bytes.len() {
            return None;
        }
    }
    Some((base, sections))
}

fn data_layout(sections: &[Section], p: &Profile) -> bool {
    p.globals.into_iter().chain([p.net.0]).all(|address| {
        sections.iter().any(|s| {
            s.flags & 0x80000000 != 0 && address >= s.start && address + 4 <= s.start + s.size
        })
    })
}

// Reject unrelated modules before reading any files from disk.
pub(crate) fn candidate(header: &[u8]) -> bool {
    headers(header).is_some_and(|(_, sections)| PROFILES.iter().any(|p| data_layout(&sections, p)))
}

fn code_offset(sections: &[Section], rva: usize) -> Option<usize> {
    sections.iter().find_map(|s| {
        let offset = rva.checked_sub(s.start)?;
        (s.flags & 0x20000000 != 0 && offset.checked_add(96)? <= s.raw.min(s.size))
            .then(|| s.offset + offset)
    })
}

// RakClient::RPC(BitStream*) has two relocated globals and a relative call.
pub(crate) fn rpc_entry(code: &[u8]) -> bool {
    code.len() >= 98
        && code.starts_with(
            b"\x8b\x81\x56\xf5\xff\xff\x85\xc0\x56\x75\x06\x32\xc0\x5e\xc2\x18\x00\x8b\x15",
        )
        && code[23..28] == [0x6a, 0, 0x52, 0x8b, 0x15]
        && code[32..40] == [0x52, 0x8b, 0x54, 0x24, 0x28, 0x52, 0x6a, 0]
        && code[83..90] == [0x81, 0xc1, 0x22, 0xf2, 0xff, 0xff, 0xe8]
        && code[94..98] == [0x5e, 0xc2, 0x18, 0]
}

fn rpc_site(bytes: &[u8], sections: &[Section]) -> Option<usize> {
    let mut found = None;
    for s in sections.iter().filter(|s| s.flags & 0x20000000 != 0) {
        let code = bytes.get(s.offset..)?.get(..s.raw.min(s.size))?;
        for (i, window) in code.windows(98).enumerate() {
            if rpc_entry(window) && found.replace(s.start + i).is_some() {
                return None;
            }
        }
    }
    found
}

fn call_target(bytes: &[u8], sections: &[Section], site: usize) -> Option<usize> {
    let at = code_offset(sections, site)?;
    if bytes[at] != 0xe8 {
        return None;
    }
    let delta = number(bytes, at + 1)? as i32;
    let target = (site + 5).checked_add_signed(delta as isize)?;
    code_offset(sections, target)?;
    Some(target)
}

// Read the owner from a chat load followed by access to the first row.
// This identifies the data layout even when every method has moved.
fn discover(bytes: &[u8], sections: &[Section], base: usize) -> Option<(Profile, [usize; 26])> {
    let mut by_first: [Vec<usize>; 256] = std::array::from_fn(|_| Vec::new());
    for (i, pattern) in SITES.iter().enumerate() {
        by_first[pattern[0].1 as usize].push(i);
    }
    let mut sites = [0; 26];
    let mut owner = None;
    for s in sections
        .iter()
        .filter(|s| s.flags & 0x22000000 == 0x20000000)
    {
        let code = bytes.get(s.offset..)?.get(..s.raw.min(s.size))?;
        for (i, block) in code.windows(96).enumerate() {
            if block.starts_with(b"\x8b\x0d")
                && block[6..18] == *b"\x8b\x81\x2e\x01\0\0\x8b\x4e\x08\x8b\x11\xc7"
            {
                let slot = number(block, 2)?.checked_sub(base)?;
                if owner.replace(slot).is_some_and(|prev| prev != slot) {
                    return None;
                }
            }
            for &index in &by_first[block[0] as usize] {
                if !SITES[index].iter().all(|&(j, value)| block[j] == value) {
                    continue;
                }
                let rva = s.start + i;
                if index == 25 && dxut_getter(bytes, sections, rva).is_none() {
                    continue;
                }
                // A second candidate invalidates only this operation.
                sites[index] = if sites[index] == 0 { rva } else { usize::MAX };
            }
        }
    }
    let sites = sites.map(|site| if site == usize::MAX { 0 } else { site });
    // The two frame paths load the input and game owners respectively.
    // Either one identifies the layout without the optional chat load.
    let slot = |index: usize, offset| {
        let start = code_offset(sections, sites[index])?;
        number(bytes, start + offset)?.checked_sub(base)
    };
    let input = slot(1, 43);
    let game = slot(10, 12);
    let mut layouts = PROFILES.iter().filter(|p| {
        owner.is_none_or(|v| v == p.globals[0])
            && (input == Some(p.globals[1]) || game == Some(p.globals[3]))
    });
    let p = *layouts.next()?;
    if layouts.next().is_some() {
        return None;
    }
    let mut sites = sites;
    if input != Some(p.globals[1]) {
        sites[1] = 0;
    }
    if game != Some(p.globals[3]) {
        sites[10] = 0;
    }
    Some((p, sites))
}

fn dxut_getter(bytes: &[u8], sections: &[Section], draw: usize) -> Option<usize> {
    // The wide wrapper uses the adjacent vtable slot and the same GetFont.
    let start = code_offset(sections, draw)?;
    let code = bytes.get(start..start + 0x34c)?;
    if code[0x1a9..0x1ac] != [0xff, 0x53, 0x38] || code[0x334..0x337] != [0xff, 0x52, 0x38] {
        return None;
    }
    let target = call_target(bytes, sections, draw + 0x11c)?;
    let offset = code_offset(sections, target)?;
    bytes[offset..]
        .starts_with(b"\x8b\x81\x3a\x01\0\0\x85\xc0\x75\x03\xc2\x04\0")
        .then_some(target)
}

pub(crate) fn identify(bytes: &[u8]) -> Option<Profile> {
    let (base, sections) = sections(bytes)?;
    let (mut p, sites) = discover(bytes, &sections, base)?;
    if !data_layout(&sections, &p) {
        return None;
    }
    p.methods.copy_from_slice(&sites[..20]);
    p.rpc = rpc_site(bytes, &sections).unwrap_or_default();
    let m = &mut p.methods;
    if m[2] == 0 || (m[1] == 0 && m[10] == 0) {
        return None;
    }
    // Only chat can need to reopen the field for a split message.
    // Dialog replies and the byte reader have independent callbacks.
    if m[14..17].contains(&0) {
        m[7] = 0;
    }
    // Follow the client's own calls. Native adapters validate the live
    // object fields, calling conventions and branch targets before use.
    let s = &mut p.screen;
    s.pool = sites[20];
    s.draw = if s.pool == 0 {
        0
    } else {
        call_target(bytes, &sections, s.pool + 0x21).unwrap_or_default()
    };
    s.print = s
        .draw
        .checked_sub(0xd7)
        .and_then(|at| call_target(bytes, &sections, at))
        .unwrap_or_default();
    s.menu = sites[21];
    s.lookup = sites[22];
    s.lookup_call = sites[23];
    s.show = sites[24].checked_sub(s.args - s.show).unwrap_or_default();
    s.args = sites[24];
    let draw = sites[25];
    p.dxut = dxut_getter(bytes, &sections, draw)
        .and_then(|get| draw.checked_sub(get))
        .map(|distance| (draw, distance))
        .unwrap_or_default();
    Some(p)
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
            let resolved = identify(&bytes).unwrap();
            assert_eq!(resolved.methods, p.methods);
            assert_eq!(resolved.dxut, p.dxut);
            assert_eq!(resolved.screen, p.screen);
            // Move every executable section without moving the data slots.
            // Relative calls stay intact. No original code RVA should survive.
            let mut relocated = bytes.clone();
            let pe = number(&bytes, 60).unwrap();
            let table = pe + 24 + (number(&bytes, pe + 20).unwrap() & 65535);
            for (i, section) in sections.iter().enumerate() {
                if section.flags & 0x20000000 != 0 {
                    let at = table + 40 * i + 12;
                    relocated[at..at + 4]
                        .copy_from_slice(&((section.start - 32) as u32).to_le_bytes());
                }
            }
            let shifted = identify(&relocated).unwrap();
            assert_eq!(shifted.methods, p.methods.map(|rva| rva - 32));
            assert_eq!(shifted.dxut.0, p.dxut.0 - 32);
            assert_eq!(shifted.screen.draw, p.screen.draw - 32);
            assert_eq!(shifted.screen.print, p.screen.print - 32);
            assert_eq!(shifted.screen.show, p.screen.show - 32);
            assert_eq!(shifted.screen.lookup_call, p.screen.lookup_call - 32);
            // Put a second frame callback at an unaligned site. Only the
            // alternate frame path can be used until the old copy is gone.
            let mut moved = bytes.clone();
            let from = code_offset(&sections, p.methods[1]).unwrap();
            let spare = p.methods[0] + 1;
            let to = code_offset(&sections, spare).unwrap();
            moved.copy_within(from..from + 96, to);
            let ambiguous = identify(&moved).unwrap();
            assert_eq!(ambiguous.methods[1], 0);
            assert_eq!(ambiguous.methods[10], p.methods[10]);
            moved[from] ^= 1;
            moved[..4].fill(0);
            assert_eq!(identify(&moved).unwrap().methods[1], spare);
            let mut optional = bytes.clone();
            optional[code_offset(&sections, p.methods[11]).unwrap()] ^= 1;
            let partial = identify(&optional).unwrap();
            assert_eq!(partial.methods[11], 0);
            assert_eq!(partial.methods[2], p.methods[2]);
            let rpc = identify(&bytes).unwrap().rpc;
            assert_ne!(rpc, 0);
            let start = code_offset(&sections, rpc).unwrap();
            let mut changed = bytes.clone();
            changed.copy_within(start..start + 98, start + 128);
            assert_eq!(identify(&changed).unwrap().rpc, 0);
            changed[start] ^= 1;
            changed[start + 128] ^= 1;
            assert_eq!(identify(&changed).unwrap().rpc, 0);
            let pe = number(&bytes, 60).unwrap();
            bytes[pe + 88] ^= 1;
            bytes[pe + 40] ^= 1;
            assert_eq!(identify(&bytes).unwrap().id, p.id);
            let change = |id: usize, data: &mut [u8]| {
                let offset = code_offset(&sections, p.methods[id]).unwrap();
                data[offset + SITES[id][0].0] ^= 1;
            };
            change(4, &mut bytes);
            let partial = identify(&bytes).unwrap();
            assert_eq!(partial.methods[4], 0);
            assert_eq!(partial.methods[3], p.methods[3]);
            change(15, &mut bytes);
            assert_eq!(identify(&bytes).unwrap().methods[7..10], [0, p.methods[8], p.methods[9]]);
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
