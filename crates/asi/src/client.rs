use sha2::{Digest, Sha256};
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
use crate::profiles::{PROFILES, Profile};
pub struct Client(usize, pub &'static Profile);
const SIZE: usize = 252;
const KEEP: usize = 100;
const START: usize = 306 + (100 - KEEP) * SIZE;
fn copy<const N: usize>(address: usize) -> Option<[u8; N]> {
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
        let hash = format!("{:x}", Sha256::digest(std::fs::read(path).ok()?));
        let p = PROFILES.iter().find(|p| p.sha256 == hash)?;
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
        let source = Client(slot.as_ptr() as usize, &PROFILES[1]);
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
