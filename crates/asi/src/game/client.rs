use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::{
    Diagnostics::Debug::ReadProcessMemory, ProcessStatus::K32EnumProcessModules,
    Threading::GetCurrentProcess,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub slot: u32,
    pub prefix: Vec<u8>,
    pub body: Vec<u8>,
    pub prefix_color: u32,
    pub color: u32,
    pub stamp: u32,
}

pub(crate) fn retained(old: &[Row], rows: &[Row]) -> usize {
    // The native array shifts toward slot zero as new rows arrive.
    // Compare whole observations, ignoring only the moving slot.
    (1..=old.len().min(rows.len()))
        .rev()
        .find(|&n| {
            old[old.len() - n..].iter().zip(rows).all(|(a, b)| {
                a.stamp == b.stamp
                    && a.body == b.body
                    && a.prefix == b.prefix
                    && a.color == b.color
                    && a.prefix_color == b.prefix_color
            })
        })
        .unwrap_or(0)
}

#[path = "client/endpoint.rs"]
mod endpoint;
pub(crate) use endpoint::{Resolver, Server};

pub trait ChatSource {
    fn server(&self) -> Option<Server> {
        None
    }
    fn rows(&self, _mode: usize) -> Option<Vec<Row>>;
    fn presentation_rows(&self, mode: usize) -> Option<(Vec<Row>, bool)> {
        self.rows(mode).map(|rows| (rows, false))
    }
}

// Common chat layout. Version-specific methods and globals are isolated in profiles.
#[cfg(test)]
use crate::profiles::PROFILES;
use crate::profiles::Profile;
pub struct Client {
    chat_slot: usize,
    pub profile: Profile,
}
const SIZE: usize = 252;
pub(crate) const KEEP: usize = 100;
const START: usize = 306 + (100 - KEEP) * SIZE;
pub(crate) fn copy<const N: usize>(address: usize) -> Option<[u8; N]> {
    let mut data = [0; N];
    read_into(address, &mut data).then_some(data)
}
pub(crate) fn read_into(address: usize, data: &mut [u8]) -> bool {
    if address < 0x10000 || data.is_empty() || address.checked_add(data.len()).is_none() {
        return false;
    }
    // Copy into private storage so a disappearing chat object cannot be dereferenced.
    let ok = unsafe {
        ReadProcessMemory(
            GetCurrentProcess(),
            address as _,
            data.as_mut_ptr().cast(),
            data.len(),
            null_mut(),
        )
    };
    ok != 0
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
fn modules() -> Option<Vec<HMODULE>> {
    let mut list = vec![null_mut(); 256];
    loop {
        let mut needed = 0;
        let capacity = std::mem::size_of_val(list.as_slice()) as u32;
        if unsafe {
            K32EnumProcessModules(
                GetCurrentProcess(),
                list.as_mut_ptr(),
                capacity,
                &mut needed,
            )
        } == 0
        {
            return None;
        }
        let count = needed as usize / size_of::<HMODULE>();
        list.resize(count, null_mut());
        if needed <= capacity {
            return Some(list);
        }
    }
}

impl Client {
    fn open(module: HMODULE) -> Option<Self> {
        let base = module as usize;
        let header = copy::<4096>(base)?;
        if !crate::interfaces::candidate(&header) {
            return None;
        }
        let path = crate::module_path(module)?;
        let p = crate::interfaces::identify(&std::fs::read(path).ok()?)?;
        Some(Self {
            chat_slot: base.checked_add(p.globals[0])?,
            profile: p,
        })
    }

    pub(crate) fn select(
        list: impl IntoIterator<Item = HMODULE>,
    ) -> Result<Option<(HMODULE, Self)>, &'static str> {
        let mut found = None;
        for module in list {
            if let Some(client) = Self::open(module) {
                if found.is_some() {
                    return Err("Multiple compatible client modules. No callbacks installed.");
                }
                found = Some((module, client));
            }
        }
        Ok(found)
    }

    pub fn find() -> Result<Option<(HMODULE, Self)>, &'static str> {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..600 {
            if let Some(list) = modules() {
                seen.retain(|module| list.contains(module));
                let found = Self::select(list.into_iter().filter(|module| seen.insert(*module)))?;
                if found.is_some() {
                    return Ok(found);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        Ok(None)
    }
}
impl ChatSource for Client {
    fn server(&self) -> Option<Server> {
        // SAMP-API CNetGame. Read only the address and port, never the display name.
        let (global, offset) = self.profile.net;
        let slot = self
            .chat_slot
            .checked_sub(self.profile.globals[0])?
            .checked_add(global)?;
        let ptr = number(&copy::<4>(slot)?) as usize;
        if ptr < 65536 {
            return None;
        }
        let base = ptr.checked_add(offset)?;
        let port_at = base.checked_add(517)?;
        let host = copy::<257>(base)?;
        let port = copy::<4>(port_at)?;
        if host != copy::<257>(base)?
            || port != copy::<4>(port_at)?
            || ptr != number(&copy::<4>(slot)?) as usize
        {
            return None;
        }
        Server::new(ptr, &host, u16::try_from(number(&port)).ok()?)
    }
    fn rows(&self, _mode: usize) -> Option<Vec<Row>> {
        self.read_history(false).map(|(rows, _)| rows)
    }

    fn presentation_rows(&self, _mode: usize) -> Option<(Vec<Row>, bool)> {
        self.read_history(true)
    }
}

impl Client {
    fn read_history(&self, allow_hidden: bool) -> Option<(Vec<Row>, bool)> {
        let ptr = number(&copy::<4>(self.chat_slot)?) as usize;
        if ptr < 0x10000 {
            return None;
        }
        let header = copy::<12>(ptr)?;
        let hidden = number(&header) == 0;
        if (hidden && !allow_hidden) || number(&header) > 100 || number(&header[8..]) > 2 {
            return None;
        }
        let start = ptr.checked_add(START)?;
        let bytes = copy::<{ KEEP * SIZE }>(start)?;
        if bytes != copy::<{ KEEP * SIZE }>(start)?
            || ptr != number(&copy::<4>(self.chat_slot)?) as usize
        {
            return None;
        }
        // A disabled stock viewport is not a statement about delivery.
        // On this path require a stable, typed history and wait for an
        // actual draw match before requesting translations.
        if hidden && (header != copy::<12>(ptr)? || bytes.chunks_exact(SIZE).any(|line| {
            let kind = number(&line[240..]);
            !matches!(kind, 0 | 2 | 4 | 8)
                || (kind != 0 && !line[32..176].contains(&0))
                || (kind == 2 && !line[4..32].contains(&0))
        })) {
            return None;
        }
        Some((parse(&bytes), hidden))
    }
}
#[cfg(test)]
#[path = "client/tests.rs"]
mod tests;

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
