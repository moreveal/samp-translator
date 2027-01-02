//! A verified interface, a player's choice and a live translation route are
//! three distinct states. Keep them separate across every renderer.
use crate::surfaces::OBJECT_TEXT;

pub const SCREEN_TEXT_OFF: u32 = 1024;
pub const CEF_OFF: u32 = 2048;
const INVERTED: u32 = SCREEN_TEXT_OFF | CEF_OFF;
const LOCALE: u32 = 3 << 6;
pub const PAUSED: u32 = 16;
const DISPLAY: u32 = 1 | 2 | 4 | 8 | 32 | INVERTED | OBJECT_TEXT;

pub fn capabilities(native: u32, room: u32, world: u32, material: u32, screen: u32) -> u32 {
    let mut bits = native | (world & 12) | (screen & SCREEN_TEXT_OFF);
    if room & 1 != 0 {
        bits |= 1 | 32;
    }
    if room & 2 != 0 {
        bits |= 256;
    }
    if material == 1 {
        bits |= OBJECT_TEXT;
    }
    bits
}

#[derive(Clone, Copy)]
pub struct Features(pub u32);
impl Features {
    // The browser may appear after the first settings frame. Keep its opt-out
    // accessible even while there are no open browser documents.
    pub fn session(installed: u32, demo: bool) -> Self {
        Self(
            installed
                | CEF_OFF
                | if demo {
                    SCREEN_TEXT_OFF | OBJECT_TEXT
                } else {
                    0
                },
        )
    }

    pub fn save(self, old: u32, submitted: u32) -> u32 {
        let absent = DISPLAY & !self.0;
        (submitted & !absent) | (old & absent)
    }

    pub fn select(self, mode: usize, saved: u32) -> Selection {
        let flags = saved & (self.0 | LOCALE | PAUSED | INVERTED);
        let source = saved & crate::preferences::SOURCE;
        let active = mode != 0
            && flags & PAUSED == 0
            && source & (crate::preferences::LEARNING | crate::preferences::SAME) == 0;
        Selection {
            active,
            flags,
            enabled: if active {
                (flags ^ INVERTED) & self.0
            } else {
                0
            },
            // Keep native input untouched until a translation direction exists.
            frame: flags
                | source
                | (self.0 << 16)
                | if !active && flags & PAUSED == 0 && source != 0 {
                    PAUSED | (1 << 31)
                } else {
                    0
                },
        }
    }
}

pub struct Selection {
    pub active: bool,
    pub flags: u32,
    pub enabled: u32,
    pub frame: u32,
}

pub fn matches(address: usize, bytes: &[u8]) -> bool {
    let mut local = [0u8; 128];
    let Some(buffer) = local.get_mut(..bytes.len()) else {
        return false;
    };
    crate::client::read_into(address, buffer) && buffer == bytes
}

pub fn calls(at: usize, target: usize) -> bool {
    crate::client::copy::<5>(at).is_some_and(|b| {
        b[0] == 0xe8
            && at
                .wrapping_add(5)
                .wrapping_add_signed(i32::from_le_bytes(b[1..].try_into().unwrap()) as isize)
                == target
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_source_never_starts_a_placeholder_worker() {
        use crate::preferences::{AUTO, LEARNING, SAME};
        let features = Features::session(1 | 768, false);
        for state in [LEARNING, SAME, SAME | AUTO] {
            let waiting = features.select(1, 1 | 768 | state);
            assert!(!waiting.active);
            assert_ne!(waiting.frame & PAUSED, 0);
            assert_eq!(waiting.enabled, 0);
        }
        assert!(features.select(1, 1 | AUTO).active);
        assert!(!features.select(1, 1 | AUTO | PAUSED).active);
    }

    #[test]
    fn pause_and_local_choices_are_independent_of_discovery() {
        let installed = capabilities(0x323, 31, 12, 1, SCREEN_TEXT_OFF);
        assert_eq!(installed, 0x172f);
        let features = Features::session(installed, false);
        let paused = features.select(1, 4947);
        assert_eq!(paused.frame >> 16 & 13, 13);
        assert_eq!(paused.enabled, 0);
        assert_eq!(features.select(1, 4931).enabled & 13, 1);
        let resumed = features.select(1, 4943);
        assert_eq!(resumed.enabled & 13, 13);
        assert_eq!(resumed.enabled & 768, 768);
        assert_eq!(features.select(0, 4943).enabled, 0);
        for world in [0, 4, 8, 12] {
            let f = Features::session(capabilities(0, 1, world, 3, 0), false);
            assert_eq!(f.select(1, 4943).enabled & (13 | OBJECT_TEXT), world | 1);
            assert_eq!(f.save(4943, 0) & 12, 12 ^ world);
        }
    }
}
