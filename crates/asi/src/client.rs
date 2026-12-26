use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::System::{
    Diagnostics::Debug::ReadProcessMemory, LibraryLoader::GetModuleHandleW,
    Threading::GetCurrentProcess,
};
use windows_sys::core::w;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub slot: u32,
    pub prefix: Vec<u8>,
    pub body: Vec<u8>,
    pub prefix_color: u32,
    pub color: u32,
    pub stamp: u32,
}

pub trait ChatSource {
    fn connection(&self) -> Option<(usize, std::net::SocketAddr)> {
        None
    }
    fn rows(&self, _mode: usize) -> Option<Vec<Row>>;
}

// Common chat layout. Version-specific methods and globals are isolated in profiles.
#[cfg(test)]
use crate::profiles::PROFILES;
use crate::profiles::Profile;
pub struct Client(usize, pub Profile);
const SIZE: usize = 252;
pub(crate) const KEEP: usize = 100;
const START: usize = 306 + (100 - KEEP) * SIZE;
pub(crate) fn copy<const N: usize>(address: usize) -> Option<[u8; N]> {
    let mut data = [0; N];
    if address < 0x10000 {
        return None;
    }
    // Copy into private storage so a disappearing chat object cannot be dereferenced.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as _,
            data.as_mut_ptr().cast(),
            N,
            null_mut(),
        )
    };
    (ok != 0).then_some(data)
}
fn number(b: &[u8]) -> u32 {
    u32::from_le_bytes(b[..4].try_into().unwrap())
}
fn field(b: &[u8]) -> Vec<u8> {
    b.iter().copied().take_while(|&v| v != 0).collect()
}
fn parse(b: &[u8]) -> Vec<Row> {
    b.as_chunks::<SIZE>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(slot, line)| {
            let kind = number(&line[240..]);
            if !matches!(kind, 2 | 4 | 8) {
                return None;
            }
            let body = field(&line[32..176]);
            if body.is_empty() {
                return None;
            }
            Some(Row {
                slot: slot as u32,
                stamp: number(line),
                prefix: if kind == 2 {
                    field(&line[4..32])
                } else {
                    vec![]
                },
                body,
                color: number(&line[244..]) & 0xffffff,
                prefix_color: number(&line[248..]) & 0xffffff,
            })
        })
        .collect()
}
impl Client {
    pub fn open(path: &Path) -> Option<Self> {
        let base = unsafe { GetModuleHandleW(w!("samp.dll")) } as usize;
        if base == 0 {
            return None;
        }
        let p = crate::interfaces::identify(&std::fs::read(path).ok()?)?;
        Some(Self(base.checked_add(p.globals[0])?, p))
    }
}
impl ChatSource for Client {
    fn connection(&self) -> Option<(usize, std::net::SocketAddr)> {
        // SAMP-API CNetGame. Read only the address and port, never the display name.
        let (global, offset) = self.1.net;
        let slot = self.0.checked_sub(self.1.globals[0])?.checked_add(global)?;
        let ptr = number(&copy::<4>(slot)?) as usize;
        if ptr < 65536 {
            return None;
        }
        let base = ptr.checked_add(offset)?;
        let host = copy::<257>(base)?;
        let port = u16::try_from(number(&copy::<4>(base.checked_add(517)?)?)).ok()?;
        if port == 0 || ptr != number(&copy::<4>(slot)?) as usize {
            return None;
        }
        let ip = std::str::from_utf8(&field(&host))
            .ok()?
            .parse::<std::net::IpAddr>()
            .ok()?
            .to_canonical();
        (!ip.is_unspecified()).then_some((ptr, std::net::SocketAddr::new(ip, port)))
    }
    fn rows(&self, _mode: usize) -> Option<Vec<Row>> {
        let ptr = number(&copy::<4>(self.0)?) as usize;
        if ptr < 0x10000 {
            return None;
        }
        let header = copy::<12>(ptr)?;
        if !(1..=100).contains(&number(&header)) || number(&header[8..]) > 2 {
            return None;
        }
        let start = ptr.checked_add(START)?;
        let bytes = copy::<{ KEEP * SIZE }>(start)?;
        if bytes != copy::<{ KEEP * SIZE }>(start)? || ptr != number(&copy::<4>(self.0)?) as usize {
            return None;
        }
        Some(parse(&bytes))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chat_storage_boundaries() {
        for size in [143, 144, 145] {
            let mut line = [0; SIZE];
            line[240] = 2;
            line[4..32].fill(b'P');
            line[32..32 + size].fill(b'x');
            let row = parse(&line).pop().unwrap();
            assert_eq!(row.body.len(), size.min(144));
            assert_eq!(row.prefix.len(), 28);
        }
    }
    #[test]
    fn snapshot() {
        let mut line = [0; SIZE];
        line[240] = 2;
        line[4..7].copy_from_slice(b"Kim");
        line[32..36].copy_from_slice(b"Taxi");
        line[244] = 255;
        let row = parse(&line).pop().unwrap();
        assert_eq!(row.body, b"Taxi");
        assert_eq!(row.prefix, b"Kim");
        assert_eq!(row.color, 255);
        line[240] = 0;
        assert!(parse(&line).is_empty());
    }
    #[cfg(target_pointer_width = "32")]
    #[test]
    fn simulated_r3_reconnect() {
        let mut chat = vec![0u8; START + SIZE * KEEP];
        chat[0] = 10;
        let last = chat.len() - SIZE;
        chat[last + 240] = 4;
        let market = include_bytes!("../../samp-text/tests/fixtures/market.cp1251");
        chat[last + 32..last + 32 + market.len()].copy_from_slice(market);
        let slot = std::cell::Cell::new(chat.as_ptr() as usize);
        let source = Client(slot.as_ptr() as usize, PROFILES[1]);
        for _ in 0..20 {
            let entries = source.rows(0).unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].body, market);
            slot.set(0);
            assert!(source.rows(0).is_none());
            slot.set(chat.as_ptr() as usize);
        }
        chat[0] = 0;
        assert!(source.rows(0).is_none());
    }
}

// Packed R3-1 TextLabel from SAMP-API. Snapshot a small slice on the game
// thread. Read failures leave that slot untouched until the next sweep.
pub const BATCH: usize = 16;
pub fn label_slice(
    pool: usize,
    start: usize,
    mut visit: impl FnMut(usize, Option<Vec<u8>>, Option<[f32; 3]>),
) -> Option<()> {
    const STRIDE: usize = 4 + 4 + 12 + 4 + 1 + 2 + 2;
    const COUNT: usize = crate::surfaces::labels::COUNT;
    if start > COUNT - BATCH {
        return None;
    }
    let used = copy::<{ 4 * BATCH }>(pool.checked_add(COUNT * STRIDE + start * 4)?)?;
    let records = copy::<{ STRIDE * BATCH }>(pool.checked_add(start * STRIDE)?)?;
    for n in 0..BATCH {
        let slot = start + n;
        match number(&used[n * 4..]) {
            0 => visit(slot, None, None),
            1 => {
                let ptr = number(&records[n * STRIDE..]) as usize;
                if let Some(text) = label_bytes(ptr) {
                    // Attached labels store an offset, not a world position.
                    let record = &records[n * STRIDE..][..STRIDE];
                    let position = (record[25..29] == [0xff; 4]).then(|| {
                        [8, 12, 16]
                            .map(|i| f32::from_le_bytes(record[i..i + 4].try_into().unwrap()))
                    });
                    visit(slot, (!text.is_empty()).then_some(text), position);
                }
            }
            _ => {}
        }
    }
    Some(())
}
fn label_bytes(ptr: usize) -> Option<Vec<u8>> {
    if ptr < 65536 {
        return None;
    }
    let mut bytes = Vec::new();
    while bytes.len() <= 4096 {
        let addr = ptr.checked_add(bytes.len())?;
        let mut block = [0u8; 128];
        let count = block.len().min(4096 - addr % 4096).min(4097 - bytes.len());
        // A short string at the end of a readable page is still valid.
        if unsafe {
            ReadProcessMemory(
                GetCurrentProcess(),
                addr as _,
                block.as_mut_ptr().cast(),
                count,
                null_mut(),
            )
        } == 0
        {
            return None;
        }
        if let Some(end) = block[..count].iter().position(|b| *b == 0) {
            bytes.extend_from_slice(&block[..end]);
            return Some(bytes);
        }
        bytes.extend_from_slice(&block[..count]);
    }
    None
}

#[test]
fn r3_label_snapshot() {
    let mut pool = vec![0u8; 2048 * 33];
    let text = b"fixture\0";
    pool[29 * 17..29 * 17 + 4].copy_from_slice(&(text.as_ptr() as usize).to_le_bytes());
    pool[29 * 2048 + 17 * 4] = 1;
    let mut hits = Vec::new();
    label_slice(pool.as_ptr() as usize, 16, |id, raw, position| {
        assert!(position.is_none());
        if let Some(t) = raw {
            hits.push((id, t));
        }
    })
    .unwrap();
    assert_eq!(hits, [(17, b"fixture".to_vec())]);
    pool[29 * 17 + 25..29 * 18].fill(0xff);
    pool[29 * 17 + 12..29 * 17 + 16].copy_from_slice(&12.5f32.to_le_bytes());
    label_slice(pool.as_ptr() as usize, 16, |id, _, position| {
        if id == 17 {
            assert_eq!(position, Some([0., 12.5, 0.]));
        }
    })
    .unwrap();
    assert!(label_slice(0, 0, |_, _, _| panic!()).is_none());
}

#[test]
#[ignore = "fixture timing only"]
fn populated_pool_cost() {
    let mut pool = vec![0u8; 2048 * 33];
    let mut text = [b'X'; 128];
    text[101] = 0;
    for id in 0..2048 {
        pool[29 * id..29 * id + 4].copy_from_slice(&(text.as_ptr() as usize).to_le_bytes());
        pool[29 * 2048 + id * 4] = 1;
    }
    let mut samples = Vec::new();
    let mut hits = 0;
    for frame in 0..2048 {
        let start = std::time::Instant::now();
        label_slice(
            pool.as_ptr() as usize,
            (frame * BATCH) % 2048,
            |_, raw, _| {
                assert_eq!(raw.unwrap().len(), 101);
                hits += 1;
            },
        )
        .unwrap();
        samples.push(start.elapsed().as_nanos());
    }
    assert_eq!(hits, 2048 * BATCH);
    samples.sort_unstable();
    println!(
        "16 occupied R3 snapshot reads p95 {} ns",
        samples[2048 * 95 / 100]
    );
}
