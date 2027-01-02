//! CMessages expands one ~k~~ACTION~ at a time using the live control
//! settings. Its result belongs to CText, independently of the server page.
//! Look up only control resources. Never inspect a translated word for keys.
use crate::client::{copy, read_into};
use std::cell::RefCell;

const MAIN: usize = 0xc1b340;
const MAX_LABEL: usize = 128;

// PC GXT v2 uses the uncomplemented CRC of uppercase resource identifiers.
const fn resource(id: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    let mut i = 0;
    while i < id.len() {
        crc ^= id[i] as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
            bit += 1;
        }
        i += 1;
    }
    crc
}

struct Key {
    id: u32,
    cap: &'static str,
    digits: u8,
}
const fn key(id: &[u8], cap: &'static str) -> Key {
    Key {
        id: resource(id),
        cap,
        digits: 0,
    }
}

// Resource identifiers describe physical buttons. This list contains no
// action defaults and no localized spellings. Only the game selects a key.
static KEYS: &[Key] = &[
    key(b"FEC_UPA", "UP"),
    key(b"FEC_DWA", "DOWN"),
    key(b"FEC_LFA", "LEFT"),
    key(b"FEC_RFA", "RIGHT"),
    key(b"FEC_IRT", "INS"),
    key(b"FEC_DLL", "DEL"),
    key(b"FEC_HME", "HOME"),
    key(b"FEC_END", "END"),
    key(b"FEC_PGU", "PGUP"),
    key(b"FEC_PGD", "PGDN"),
    key(b"FEC_FWS", "NUM /"),
    key(b"FECSTAR", "NUM *"),
    key(b"FEC_PLS", "NUM +"),
    key(b"FEC_MIN", "NUM -"),
    key(b"FEC_DOT", "NUM ."),
    key(b"FEC_NLK", "NUMLOCK"),
    key(b"FEC_ETR", "NUM ENTER"),
    key(b"FEC_SLK", "SCROLL LOCK"),
    key(b"FEC_PSB", "BREAK"),
    key(b"FEC_BSP", "BSPACE"),
    key(b"FEC_TAB", "TAB"),
    key(b"FEC_CLK", "CAPSLOCK"),
    key(b"FEC_RTN", "RETURN"),
    key(b"FEC_LSF", "LSHIFT"),
    key(b"FEC_RSF", "RSHIFT"),
    key(b"FEC_SFT", "SHIFT"),
    key(b"FEC_LCT", "LCTRL"),
    key(b"FEC_RCT", "RCTRL"),
    key(b"FEC_LAL", "LALT"),
    key(b"FEC_RAL", "RALT"),
    key(b"FEC_LWD", "LWIN"),
    key(b"FEC_RWD", "RWIN"),
    key(b"FEC_WRC", "MENU"),
    key(b"FEC_AST", "*"),
    key(b"FEC_SPC", "SPACE"),
    key(b"FEC_MSL", "LMB"),
    key(b"FEC_MSM", "MMB"),
    key(b"FEC_MSR", "RMB"),
    key(b"FEC_MWF", "WHEEL UP"),
    key(b"FEC_MWB", "WHEEL DOWN"),
    key(b"FEC_MXO", "MXB1"),
    key(b"FEC_MXT", "MXB2"),
    Key {
        digits: 2,
        ..key(b"FEC_FNC", "F")
    },
    Key {
        digits: 1,
        ..key(b"FEC_NMN", "NUM")
    },
    Key {
        digits: 3,
        ..key(b"FEC_JBO", "JOY")
    },
];

struct Label {
    key: &'static Key,
    bytes: Box<[u8]>,
}
impl Label {
    fn number<'a>(&self, name: &'a [u8]) -> Option<&'a [u8]> {
        if self.key.digits == 0 {
            return (self.bytes.as_ref() == name).then_some(&[]);
        }
        let at = self.bytes.windows(3).position(|v| v == b"~1~")?;
        let digits = name
            .strip_prefix(&self.bytes[..at])?
            .strip_suffix(&self.bytes[at + 3..])?;
        (!digits.is_empty()
            && digits.len() <= self.key.digits as usize
            && digits.iter().all(u8::is_ascii_digit))
        .then_some(digits)
    }
}
fn identify(labels: &[Label], name: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut matches = labels
        .iter()
        .filter_map(|v| Some((v.key.cap.as_bytes(), v.number(name)?)));
    let (cap, number) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let n = cap.len() + number.len();
    let dest = out.get_mut(..n)?;
    dest[..cap.len()].copy_from_slice(cap);
    dest[cap.len()..].copy_from_slice(number);
    Some(n)
}

fn u32_at(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}

// Only copy the fixed-size key directory and the bounded control labels.
// No pointer into a replaceable language table survives a read.
fn snapshot(header: [u8; 16]) -> Option<Vec<Label>> {
    let base = u32_at(&header, 0) as usize;
    let count = u16::from_le_bytes([header[4], header[5]]) as usize;
    let data = u32_at(&header, 8) as usize;
    let size = u32_at(&header, 12) as usize;
    if !(1..=32767).contains(&count) || !(1..=32 * 1024 * 1024).contains(&size) || data < 0x10000 {
        return None;
    }
    let end = data.checked_add(size)?;
    let mut entries = vec![0; count * 8];
    if !read_into(base, &mut entries) {
        return None;
    }
    let entries = entries.as_chunks::<8>().0;
    if !entries.is_sorted_by_key(|e| u32_at(e, 4)) {
        return None;
    }
    let mut labels = Vec::with_capacity(KEYS.len());
    for key in KEYS {
        let i = entries.partition_point(|e| u32_at(e, 4) < key.id);
        let Some(e) = entries.get(i) else { continue };
        if u32_at(e, 4) != key.id
            || entries
                .get(i + 1)
                .is_some_and(|next| u32_at(next, 4) == key.id)
        {
            continue;
        }
        let address = u32_at(e, 0) as usize;
        if !(data..end).contains(&address) {
            continue;
        }
        let mut buf = [0; MAX_LABEL];
        let block = &mut buf[..(end - address).min(MAX_LABEL)];
        if !read_into(address, block) {
            continue;
        }
        let Some(n) = block.iter().position(|&b| b == 0) else {
            continue;
        };
        if n > 0 {
            labels.push(Label {
                key,
                bytes: block[..n].into(),
            });
        }
    }
    (!labels.is_empty()).then_some(labels)
}

#[derive(Default)]
struct Catalog {
    header: Option<[u8; 16]>,
    refreshed: Option<std::time::Instant>,
    labels: Vec<Label>,
}
impl Catalog {
    fn lookup(&mut self, root: usize, name: &[u8], out: &mut [u8]) -> Option<usize> {
        let header = copy::<16>(root)?;
        // A language reload can reuse the same allocations. Bound the cache
        // lifetime and cache failures too, so a missing table is cheap.
        if self.header != Some(header) || self.refreshed.is_none_or(|t| t.elapsed().as_secs() >= 1)
        {
            let labels = snapshot(header).unwrap_or_default();
            if copy::<16>(root)? != header {
                return None;
            }
            self.labels = labels;
            self.header = Some(header);
            self.refreshed = Some(std::time::Instant::now());
        }
        identify(&self.labels, name, out)
    }
}
thread_local! {static ACTIVE:RefCell<Catalog>=RefCell::new(Catalog::default());}

// The caller passes only the isolated result of the client's key resolver.
// UTF-8 input is already usable. No repair is attempted on the whole line.
#[unsafe(no_mangle)]
unsafe extern "C" fn st_gta_key_utf8(key: *const u8, len: u32, out: *mut u8, cap: u32) -> u32 {
    if key.is_null() || out.is_null() || !(1..=800).contains(&len) || !(1..=4097).contains(&cap) {
        return 0;
    }
    let name = unsafe { std::slice::from_raw_parts(key, len as usize) };
    let dest = unsafe { std::slice::from_raw_parts_mut(out, cap as usize) };
    if let Some(to) = dest.get_mut(..name.len())
        && std::str::from_utf8(name).is_ok_and(|s| !s.chars().any(char::is_control))
    {
        to.copy_from_slice(name);
        return len;
    }
    let root = MAIN;
    #[cfg(test)]
    let root = if TEST_ROOT.get() != 0 {
        TEST_ROOT.get()
    } else {
        root
    };
    ACTIVE
        .with(|cache| cache.try_borrow_mut().ok()?.lookup(root, name, dest))
        .unwrap_or(0) as u32
}

#[cfg(test)]
thread_local! { static TEST_ROOT:std::cell::Cell<usize>=const{std::cell::Cell::new(0)}; }

#[cfg(test)]
pub(super) fn exercise_tables(mut visit: impl FnMut(usize, [Vec<u8>; 5])) {
    let Some(paths) = std::env::var_os("SAMP_TEST_GXTS") else {
        return;
    };
    for (index, path) in std::env::split_paths(&paths).enumerate() {
        let disk = std::fs::read(path).unwrap();
        let start = disk.windows(4).position(|s| s == b"TKEY").unwrap();
        let n = u32_at(&disk, start + 4) as usize;
        let mut keys = disk[start + 8..start + 8 + n].to_vec();
        let at = start + 8 + n;
        assert_eq!(&disk[at..at + 4], b"TDAT");
        let data = &disk[at + 8..at + 8 + u32_at(&disk, at + 4) as usize];
        let base = data.as_ptr() as u32;
        // TKey::PatchOffsets promotes file offsets to live 32-bit addresses.
        for pair in keys.chunks_exact_mut(8) {
            let address = base.checked_add(u32_at(pair, 0)).unwrap();
            pair[..4].copy_from_slice(&address.to_le_bytes());
        }
        let header = [
            keys.as_ptr() as u32,
            (n / 8) as u32,
            base,
            data.len() as u32,
        ];
        let root = header.as_ptr() as usize;
        let labels = snapshot(copy(root).unwrap()).unwrap();
        let get = |id: &[u8]| {
            labels
                .iter()
                .find(|l| l.key.id == resource(id))
                .unwrap()
                .bytes
                .to_vec()
        };
        let caps = [
            get(b"FEC_UPA"),
            get(b"FEC_DWA"),
            get(b"FEC_LFA"),
            get(b"FEC_RFA"),
            get(b"FEC_LSF"),
        ];
        TEST_ROOT.set(root);
        ACTIVE.with(|cache| *cache.borrow_mut() = Catalog::default());
        let mut verified = 0;
        for l in &labels {
            if l.key.digits != 0 {
                continue;
            }
            let mut out = [0u8; 128];
            let n = unsafe {
                st_gta_key_utf8(
                    l.bytes.as_ptr(),
                    l.bytes.len() as u32,
                    out.as_mut_ptr(),
                    128,
                )
            } as usize;
            assert!(n > 0, "table {index} control {}", l.key.cap);
            let expected = std::str::from_utf8(&l.bytes).unwrap_or(l.key.cap);
            assert_eq!(std::str::from_utf8(&out[..n]).unwrap(), expected);
            verified += 1;
        }
        println!(
            "Control table {index}, {verified} fixed button labels, {} non-ASCII navigation labels",
            caps.iter().filter(|v| !v.is_ascii()).count()
        );
        visit(index, caps);
        TEST_ROOT.set(0);
        ACTIVE.with(|cache| *cache.borrow_mut() = Catalog::default());
        std::hint::black_box((&header, keys, data));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn duplicate_invalid_and_numbered_bindings() {
        let mut out = [0u8; 16];
        let label = |id, bytes: &[u8]| Label {
            key: KEYS.iter().find(|k| k.id == resource(id)).unwrap(),
            bytes: bytes.into(),
        };
        let labels = [label(b"FEC_LSF", b"\x81"), label(b"FEC_RSF", b"\x81")];
        assert_eq!(identify(&labels, b"\x81", &mut out), None);
        assert_eq!(identify(&labels[..1], b"\x81", &mut out[..3]), None);
        assert_eq!(identify(&labels[..1], b"\x82", &mut out), None);
        let num = [label(b"FEC_NMN", b"\x98 ~1~")];
        assert_eq!(identify(&num, b"\x98 2", &mut out), Some(4));
        assert_eq!(&out[..4], b"NUM2");
        assert_eq!(identify(&num, b"\x98 Z", &mut out), None);
        let text = "跳跃".as_bytes();
        assert_eq!(
            unsafe { st_gta_key_utf8(text.as_ptr(), text.len() as u32, out.as_mut_ptr(), 16) },
            6
        );
        assert_eq!(&out[..6], text);
        assert!(snapshot([0; 16]).is_none());
    }
    #[test]
    fn local_button_tables() {
        exercise_tables(|_, _| {});
    }
}
