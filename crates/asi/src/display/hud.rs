//! SA-MP supplies provenance only. The game retains the message, its queue,
//! animation and clock. Measure and draw through the same active font callback.
use crate::{
    client::copy,
    compat::{calls, matches},
    gta::replacement,
    surfaces::display_epoch,
};
use minhook::MinHook;
use crate::native::DisplayEvent::*;
use samp_text::{glyphs::Surface, presentation::Field};
use std::time::{Duration, Instant};
use std::{cell::RefCell, ffi::c_void, ptr::null_mut};

const PROCESS: usize = 0x71a220;
const PRINT: usize = 0x71a700;
const BOTTOM: usize = 0x71a820;
const MESSAGES: usize = 0xc1a970;
const CLOCK: usize = 0xb7cb84;
const HUD: usize = 0xbaacc0;
const STYLES: usize = 7;
const LINE: usize = 128;
const STRIDE: usize = 4 * 48;

type Show = unsafe extern "thiscall" fn(*mut c_void, *const u8, i32, i32);
type Process = unsafe extern "C" fn(bool, f32, f32, *const u8) -> i16;
type Print = unsafe extern "C" fn(f32, f32, *const u8);

static mut ORIGINAL_SHOW: *mut c_void = null_mut();
static mut ORIGINAL_PROCESS: *mut c_void = null_mut();
static mut ORIGINAL_PRINT: *mut c_void = null_mut();
static mut ORIGINAL_BOTTOM: *mut c_void = null_mut();
static mut SOURCE: usize = 0;
static mut ADVANCE: usize = 0;
static mut EXPAND: usize = 0;

unsafe extern "C" {
    fn st_hud_fit(
        raw: *const u8,
        current: *const u8,
        translated: *const u8,
        advance: usize,
        expand: usize,
        centered_width: f32,
        out: *mut u8,
    ) -> bool;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Message {
    source: usize,
    duration: u32,
    start: u32,
}

impl Message {
    fn read(style: usize) -> Option<Self> {
        let header = copy::<16>(MESSAGES + STRIDE * style)?;
        Some(Self {
            source: usize::from_le_bytes(header[..4].try_into().ok()?),
            duration: u32::from_le_bytes(header[8..12].try_into().ok()?),
            start: u32::from_le_bytes(header[12..16].try_into().ok()?),
        })
    }

    fn active(self, current: Self, clock: u32) -> bool {
        self == current && self.duration > 0 && clock.wrapping_sub(self.start) < self.duration
    }

    // Validate the actual active record written during this display call.
    // An older queued entry can reuse the same scratch pointer and duration.
    fn belongs_to(self, source: usize, duration: i32, before: u32, after: u32) -> bool {
        source != 0
            && self.source == source
            && duration > 0
            && self.duration == duration as u32
            && self.start.wrapping_sub(before) <= after.wrapping_sub(before)
            && self.active(self, after)
    }
}

struct Ticket {
    message: Message,
    epoch: u32,
    bytes: [u8; LINE],
    len: usize,
}

#[derive(Default)]
struct Slot {
    revision: u32,
    ticket: Option<Ticket>,
}

thread_local! {
    static SLOTS: RefCell<[Slot; STYLES]> = RefCell::new(Default::default());
}

fn terminated(bytes: &[u8]) -> Option<usize> {
    bytes.iter().position(|&b| b == 0).filter(|&n| n > 0)
}

fn capture(style: usize, duration: i32, source_slot: usize, before: u32) -> Option<Ticket> {
    let source = usize::from_le_bytes(copy(source_slot)?);
    let message = Message::read(style)?;
    let after = u32::from_le_bytes(copy(CLOCK)?);
    if !message.belongs_to(source, duration, before, after) {
        return None;
    }
    let bytes = copy::<LINE>(source)?;
    let len = terminated(&bytes)?;
    Some(Ticket {
        message,
        epoch: display_epoch(),
        bytes,
        len,
    })
}

unsafe extern "thiscall" fn show(game: *mut c_void, text: *const u8, duration: i32, style: i32) {
    let original = unsafe { std::mem::transmute::<*mut c_void, Show>(ORIGINAL_SHOW) };
    let before = copy(CLOCK).map(u32::from_le_bytes);
    unsafe { original(game, text, duration, style) };
    let id = style as usize;
    if id >= STYLES {
        return;
    }
    let ticket = before.and_then(|clock| capture(id, duration, unsafe { SOURCE }, clock));
    HudShow.record();
    if ticket.is_some() {
        HudOwnedMessage.record();
    }
    SLOTS.with(|slots| {
        if let Ok(mut slots) = slots.try_borrow_mut() {
            let slot = &mut slots[id];
            slot.revision = slot.revision.wrapping_add(1);
            slot.ticket = ticket;
        }
    });
}

fn style_for(address: usize) -> Option<usize> {
    let offset = address.checked_sub(HUD)?;
    (offset < LINE * STYLES && offset.is_multiple_of(LINE)).then_some(offset / LINE)
}

// DrawOddJobMessage centers styles 3, 4 and 6. Their native center widths
// exceed half the viewport. Keep that narrower budget for expanded captions.
fn centered_width(style: usize, x: f32) -> f32 {
    if matches!(style, 3 | 4 | 6) && x.is_finite() && x > 0.0 {
        x
    } else {
        0.0
    }
}

fn draw(style: usize, x: f32, out: &mut [u8; LINE]) -> Option<()> {
    HudPrint.record();
    SLOTS.with(|slots| {
        let mut slots = slots.try_borrow_mut().ok()?;
        let slot = &mut slots[style];
        let ticket = slot.ticket.as_ref()?;
        let clock = u32::from_le_bytes(copy(CLOCK)?);
        if ticket.epoch != display_epoch()
            || !ticket.message.active(Message::read(style)?, clock)
        {
            slot.ticket = None;
            return None;
        }
        // The client scratch pointer is shared across styles. Compare the owned
        // snapshot with this slot's actual expanded HUD bytes in st_hud_fit.
        let current = copy::<LINE>(HUD + LINE * style)?;
        terminated(&current)?;
        // Preserve the first observed deadline across later lookups. The
        // engine clock and live record remain authoritative on every draw.
        let remaining = ticket.message.duration - clock.wrapping_sub(ticket.message.start);
        let until = Instant::now().checked_add(Duration::from_millis(remaining.into()))?;
        let mut translated = [0; LINE];
        if !replacement(
            Field::GameText(style as u8),
            Surface::GameText,
            slot.revision,
            &ticket.bytes[..ticket.len],
            Some(until),
            &mut translated,
        ) {
            return None;
        }
        HudTranslated.record();
        unsafe {
            st_hud_fit(
                ticket.bytes.as_ptr(),
                current.as_ptr(),
                translated.as_ptr(),
                ADVANCE,
                EXPAND,
                centered_width(style, x),
                out.as_mut_ptr(),
            )
            .then_some(())
            .inspect(|_| HudFit.record())
        }
    })
}

unsafe extern "C" fn process(print: bool, x: f32, y: f32, text: *const u8) -> i16 {
    let original = unsafe { std::mem::transmute::<*mut c_void, Process>(ORIGINAL_PROCESS) };
    if let Some(style) = style_for(text as usize) {
        let mut out = [0; LINE];
        if draw(style, x, &mut out).is_some() {
            return unsafe { original(print, x, y, out.as_ptr()) };
        }
    }
    unsafe { original(print, x, y, text) }
}

// CFont::PrintStringFromBottom measures before it calls PrintString.
// Route each verified style through just one of these public font methods.
// In particular, never change a bottom-aligned caption after measurement.
fn print_style(bottom: bool, address: usize) -> Option<usize> {
    let style = style_for(address)?;
    matches!((bottom, style), (true, 1 | 2 | 4) | (false, 3 | 5 | 6)).then_some(style)
}

unsafe extern "C" fn print<const FROM_BOTTOM: bool>(x: f32, y: f32, text: *const u8) {
    let original = unsafe {
        std::mem::transmute::<*mut c_void, Print>(if FROM_BOTTOM {
            ORIGINAL_BOTTOM
        } else {
            ORIGINAL_PRINT
        })
    };
    if let Some(style) = print_style(FROM_BOTTOM, text as usize) {
        let mut out = [0; LINE];
        if draw(style, x, &mut out).is_some() {
            return unsafe { original(x, y, out.as_ptr()) };
        }
    }
    unsafe { original(x, y, text) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FontPath {
    Process,
    Print { direct: bool, bottom: bool },
}

fn font_path(
    processor: Option<[u8; 6]>,
    direct: Option<[u8; 12]>,
    bottom: Option<[u8; 15]>,
    dispatch: bool,
    measure: bool,
    compose: bool,
) -> Option<FontPath> {
    if dispatch && processor == Some([0x81, 0xec, 0x2c, 1, 0, 0]) {
        return Some(FontPath::Process);
    }
    // Validate the SDK entries independently. An occupied processor is never
    // inspected beyond its entry or selected as a detour in the fallback.
    let direct = dispatch
        && direct
            == Some([
                0x83, 0xec, 0x10, 0x53, 0x8b, 0x5c, 0x24, 0x20, 0x8a, 0x03, 0x3c, 0x2a,
            ]);
    let bottom = measure
        && compose
        && bottom
            == Some([
                0x51, 0x8b, 0x44, 0x24, 0x0c, 0x56, 0x8b, 0x74, 0x24, 0x14, 0x57, 0x8b, 0x7c, 0x24,
                0x10,
            ]);
    (direct || bottom).then_some(FontPath::Print { direct, bottom })
}

// The same temporary string pointer must feed AddBigMessage and the active
// queue record. Never claim a HUD slot based on rendered text alone.
fn source_slot(base: usize, p: crate::profiles::Screen) -> Option<usize> {
    let slot = usize::from_le_bytes(copy(base + p.args + 8)?);
    (matches(base + p.show, &[0x55, 0x8b, 0xec])
        && matches(base + p.args, &[0xff, 0x75, 0x10, 0xff, 0x75, 0x0c, 0xff, 0x35])
        && matches(base + p.args + 12, &[0xb8, 0xb0, 0xf2, 0x69, 0, 0xff, 0xd0])
        && matches(base + p.args + 23, &[0xc2, 0x0c, 0])
        && slot == base + p.slot)
        .then_some(slot)
}

pub unsafe fn install(base: usize, p: crate::profiles::Screen) -> &'static str {
    if p.show == 0 || p.args == 0 {
        return "GameText unavailable: missing or ambiguous display callback\n";
    }
    let Some(slot) = source_slot(base, p) else {
        return "GameText unavailable: display ABI mismatch\n";
    };
    // Only the HUD checks advances from its own string width routine.
    let advance = if calls(0x71a2a5, 0x71a0e0)
        && calls(0x71a1c7, 0x719750)
        && copy::<4>(0x719750) == Some([0x8a, 0x44, 0x24, 4])
    {
        0x719750
    } else {
        0
    };
    let Some(path) = font_path(
        copy(PROCESS),
        copy(PRINT),
        copy(BOTTOM),
        calls(0x71a802, PROCESS),
        calls(0x71a834, PROCESS),
        calls(0x71a8a3, PRINT),
    ) else {
        return "GameText unavailable: no verified processing or print entry\n";
    };
    if advance == 0 {
        return "GameText unavailable: character advance unavailable\n";
    }
    if copy::<4>(CLOCK).is_none() || Message::read(0).is_none() || copy::<LINE>(HUD).is_none() {
        return "GameText unavailable: clock or active HUD storage unreadable\n";
    }
    let source = (base + p.show) as *mut c_void;
    unsafe {
        let Ok(a) = MinHook::create_hook(source, show as *mut c_void) else {
            return "GameText unavailable: display already owned\n";
        };
        SOURCE = slot;
        ORIGINAL_SHOW = a;
        ADVANCE = advance;
        EXPAND = if calls(0x69f018, 0x69e160) && copy::<4>(0x69e160) == Some([0x8b, 0x54, 0x24, 4])
        {
            0x69e160
        } else {
            0
        };
        let mut owned = Vec::with_capacity(2);
        let mut attach = |address: usize, callback: *mut c_void, original: *mut *mut c_void| {
            let entry = address as *mut c_void;
            let Ok(saved) = MinHook::create_hook(entry, callback) else {
                return false;
            };
            *original = saved;
            if MinHook::enable_hook(entry).is_err() {
                let _ = MinHook::remove_hook(entry);
                return false;
            }
            owned.push(entry);
            true
        };
        let status = match path {
            FontPath::Process => {
                attach(PROCESS, process as *mut c_void, &raw mut ORIGINAL_PROCESS);
                "GameText: timed HUD fields active\n"
            }
            FontPath::Print { direct, bottom } => {
                let direct = direct
                    && attach(
                        PRINT,
                        print::<false> as *mut c_void,
                        &raw mut ORIGINAL_PRINT,
                    );
                let bottom = bottom
                    && attach(
                        BOTTOM,
                        print::<true> as *mut c_void,
                        &raw mut ORIGINAL_BOTTOM,
                    );
                match (direct, bottom) {
                    (true, true) => "GameText: timed HUD via direct and bottom print\n",
                    (true, false) => "GameText: timed HUD via direct print only\n",
                    _ => "GameText: timed HUD via bottom print only\n",
                }
            }
        };
        if owned.is_empty() || MinHook::enable_hook(source).is_err() {
            let _ = MinHook::remove_hook(source);
            for entry in owned {
                let _ = MinHook::remove_hook(entry);
            }
            return "GameText unavailable: activation failed\n";
        }
        crate::native::screen_text_available();
        status
    }
}

#[cfg(test)]
pub fn check_layout(base: usize, p: crate::profiles::Screen) {
    assert_eq!(source_slot(base, p), Some(base + p.slot));
    unsafe {
        let addr = (base + p.show) as *mut c_void;
        MinHook::create_hook(addr, show as *mut c_void).unwrap();
        MinHook::remove_hook(addr).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occupied_processor_uses_only_independently_verified_print_methods() {
        let direct = Some([
            0x83, 0xec, 0x10, 0x53, 0x8b, 0x5c, 0x24, 0x20, 0x8a, 0x03, 0x3c, 0x2a,
        ]);
        let bottom = Some([
            0x51, 0x8b, 0x44, 0x24, 0x0c, 0x56, 0x8b, 0x74, 0x24, 0x14, 0x57, 0x8b, 0x7c, 0x24,
            0x10,
        ]);
        let occupied = Some([0xe9, 0, 0, 0, 0, 0]);
        assert_eq!(
            font_path(
                Some([0x81, 0xec, 0x2c, 1, 0, 0]),
                direct,
                bottom,
                true,
                true,
                true
            ),
            Some(FontPath::Process)
        );
        assert_eq!(
            font_path(occupied, direct, bottom, true, true, true),
            Some(FontPath::Print {
                direct: true,
                bottom: true
            })
        );
        assert_eq!(
            font_path(occupied, direct, bottom, true, false, true),
            Some(FontPath::Print {
                direct: true,
                bottom: false
            })
        );
        assert_eq!(
            font_path(occupied, None, bottom, false, true, true),
            Some(FontPath::Print {
                direct: false,
                bottom: true
            })
        );
        assert_eq!(font_path(occupied, None, bottom, false, true, false), None);
        assert_eq!(
            font_path(occupied, Some([0; 12]), Some([0; 15]), true, true, true),
            None
        );
        for style in 0..STYLES {
            let slot = HUD + LINE * style;
            let from_bottom = print_style(true, slot);
            let direct = print_style(false, slot);
            assert_ne!((direct.is_some(), from_bottom.is_some()), (true, true));
            assert_eq!(from_bottom, matches!(style, 1 | 2 | 4).then_some(style));
            assert_eq!(direct, matches!(style, 3 | 5 | 6).then_some(style));
            assert_eq!(print_style(true, slot + 1), None);
            assert_eq!(print_style(false, slot + 1), None);
        }
    }

    #[test]
    fn overlapping_hud_styles_require_a_current_record_and_per_style_width() {
        let current = Message {
            source: 123,
            duration: 7000,
            start: 17,
        };
        assert!(current.belongs_to(123, 7000, 17, 17));
        assert!(!current.belongs_to(123, 7000, 18, 19));
        assert!(!current.belongs_to(123, 5000, 17, 17));
        assert!(!current.belongs_to(124, 7000, 17, 17));
        assert!(!current.belongs_to(123, -1, 17, 17));
        assert!(!current.belongs_to(123, 7000, 17, 7017));
        assert!(current.belongs_to(123, 7000, u32::MAX - 2, 18));
        for style in [3, 4, 6] {
            assert_eq!(centered_width(style, 800.0), 800.0);
            assert_eq!(centered_width(style, f32::NAN), 0.0);
            assert_eq!(centered_width(style, -1.0), 0.0);
        }
        for style in [0, 1, 2, 5] {
            assert_eq!(centered_width(style, 800.0), 0.0);
        }
    }

    #[test]
    fn hud_ownership_requires_a_live_exact_slot_even_across_clock_wrap() {
        for i in 0..STYLES {
            assert_eq!(style_for(HUD + LINE * i), Some(i));
            assert_eq!(style_for(HUD + LINE * i + 1), None);
        }
        assert_eq!(style_for(HUD - 1), None);
        assert_eq!(style_for(HUD + STYLES * LINE), None);
        assert_eq!(terminated(&[b'X'; LINE]), None);
        let msg = Message {
            source: 123,
            start: u32::MAX - 9,
            duration: 20,
        };
        assert!(msg.active(msg, 9));
        assert!(!msg.active(msg, 10));
        assert!(!msg.active(Message { source: 456, ..msg }, 8));
        assert!(!msg.active(Message { start: 5, ..msg }, 8));
        assert!(!msg.active(
            Message {
                duration: 21,
                ..msg
            },
            8
        ));
    }
}
