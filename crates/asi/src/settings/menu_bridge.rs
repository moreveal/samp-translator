//! classic menu text lookup. GTA's DisplayStandardMenu resolves column
//! headings and items through TheText.Get. It still owns item scaling, input,
//! selection and drawing. The original CMenu is never edited.
use crate::client::copy;
use crate::native::DisplayEvent::*;
use minhook::MinHook;
use samp_text::{glyphs::Surface, presentation::Field};
use std::{
    cell::Cell,
    ffi::c_void,
    sync::atomic::{AtomicPtr, AtomicU32, Ordering},
};

#[cfg(test)]
const LINE: usize = 32;
const SLOTS: usize = 1 + 12 * 2 + 2;
static ORIGINAL: [AtomicPtr<c_void>; 3] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 3];
static GENERATION: AtomicU32 = AtomicU32::new(0);

thread_local! {
    // Two consecutive lookups can both be live in the same render pass.
    // One stable, NUL-terminated buffer per field avoids aliasing their text.
    static TEXT: [Cell<[u8; 33]>; SLOTS] = const { [const { Cell::new([0; 33]) }; SLOTS] };
}

// SA-MP has already stripped "SAMP" from the menu key. The remaining three
// characters name a field, without identifying its player or its content.
fn slot(key: [u8; 4], columns: u8) -> Option<(usize, Field)> {
    if !(1..=2).contains(&columns) {
        return None;
    }
    match key {
        [b'H', b'E', b'D', 0] => Some((0, Field::MenuTitle)),
        [b'R', b'W', n @ b'1'..=b'2', 0] if n - b'1' < columns => {
            let column = n - b'1';
            Some((25 + usize::from(column), Field::MenuHeader(column)))
        }
        [c @ b'0'..=b'1', t @ b'0'..=b'1', u @ b'0'..=b'9', 0] => {
            let row = (t - b'0') * 10 + u - b'0';
            let column = c - b'0';
            (column < columns && row < 12).then_some((
                1 + usize::from(row) * 2 + usize::from(column),
                Field::MenuCell { row, column },
            ))
        }
        _ => None,
    }
}

fn resolve<const LINE: usize>(
    pool: usize,
    name: usize,
    original: usize,
    translate: impl FnOnce(Field, &[u8], &mut [u8]) -> bool,
) -> Option<*mut u8> {
    if original == 0 {
        return None;
    }
    // The pool owns the active ID. CMenu::AddItem writes a fixed-stride
    // string without maintaining the optional per-column length metadata.
    let [id] = copy::<1>(pool.checked_add(0x400)?)?;
    if id >= 128 {
        return None;
    }
    let object = pool.checked_add(usize::from(id) * 4)?;
    if u32::from_le_bytes(copy(object.checked_add(0x200)?)?) == 0 {
        return None;
    }
    let menu = u32::from_le_bytes(copy(object)?) as usize;
    let [columns] = copy::<1>(menu.checked_add(1 + SLOTS * LINE + 16)?)?;
    let (index, field) = slot(copy(name)?, columns)?;
    if menu.checked_add(1 + index * LINE)? != original {
        return None;
    }
    let bytes = copy::<LINE>(original)?;
    let len = bytes.iter().position(|&b| b == 0)?;
    let mut out = [0; LINE];
    if len == 0 || !translate(field, &bytes[..len], &mut out) || out[0] == 0 || !out.contains(&0) {
        return None;
    }
    TEXT.try_with(|storage| {
        let mut buffer = [0; 33];
        buffer[..LINE].copy_from_slice(&out);
        storage[index].set(buffer);
        storage[index].as_ptr().cast::<u8>()
    })
    .ok()
}

type Transition = unsafe extern "thiscall" fn(*mut c_void);
type Lookup = unsafe extern "thiscall" fn(*mut c_void, *const u8) -> *mut u8;

unsafe extern "thiscall" fn show(menu: *mut c_void) {
    MenuShow.record();
    let original: Transition = unsafe { std::mem::transmute(ORIGINAL[0].load(Ordering::Acquire)) };
    GENERATION.fetch_add(2, Ordering::AcqRel);
    unsafe { original(menu) }
}

unsafe extern "thiscall" fn hide(menu: *mut c_void) {
    MenuHide.record();
    let original: Transition = unsafe { std::mem::transmute(ORIGINAL[1].load(Ordering::Acquire)) };
    GENERATION.fetch_add(2, Ordering::AcqRel);
    unsafe { original(menu) }
}

unsafe extern "thiscall" fn lookup<const LINE: usize>(
    pool: *mut c_void,
    name: *const u8,
) -> *mut u8 {
    MenuLookup.record();
    let original: Lookup = unsafe { std::mem::transmute(ORIGINAL[2].load(Ordering::Acquire)) };
    let revision = GENERATION.load(Ordering::Acquire);
    let text = unsafe { original(pool, name) };
    resolve::<LINE>(
        pool as usize,
        name as usize,
        text as usize,
        |field, raw, out| {
            MenuOwnedField.record();
            crate::gta::replacement(field, Surface::Menu, revision, raw, None, out)
                && GENERATION.load(Ordering::Acquire) == revision
        },
    )
    .inspect(|_| MenuReplacement.record())
    .unwrap_or(text)
}

fn layout(base: usize, p: crate::profiles::Screen) -> Result<(), &'static str> {
    let call = |site: usize, target: usize| {
        copy::<5>(base + site).is_some_and(|b| {
            b[0] == 0xe8
                && (site + 5)
                    .wrapping_add_signed(i32::from_le_bytes(b[1..].try_into().unwrap()) as isize)
                    == target
        })
    };
    // Show and Hide operate on the CMenu itself, not the pool's ID argument.
    let (columns, handle, stride) = match p.line {
        32 => (0x71, 0xb4, [0xc1, 0xe0, 5, 0x8d, 0x44, 8, 0x21]),
        33 => (0x8c, 0xcf, [0x6b, 0xc0, 33, 0x8d, 0x44, 8, 0x22]),
        _ => return Err("Classic menu unavailable: unknown field size\n"),
    };
    if !call(p.lookup - 102, p.menu)
        || !call(p.lookup - 21, p.menu - 0xd0)
        || copy::<6>(base + p.menu) != Some([0x51, 0x53, 0x55, 0x56, 0x8b, 0xf1])
        || copy::<7>(base + p.menu + 24) != Some([0x0f, 0xb6, 0x86, columns, 3, 0, 0])
        || copy::<6>(base + p.menu - 0xd0) != Some([0x8b, 0x81, handle, 3, 0, 0])
    {
        return Err("Classic menu unavailable: show or hide layout mismatch\n");
    }
    // The resolver uses the current pool slot and returns a borrowed pointer.
    if !call(p.lookup_call, p.lookup)
        || copy::<7>(base + p.lookup) != Some([0x51, 0x8a, 0x81, 0, 4, 0, 0])
        || !call(p.lookup + 57, p.menu - 0x90)
        || !call(p.lookup + 310, p.menu - 0xb0)
        || !call(p.lookup + 338, p.menu - 0xb0)
        || copy::<3>(base + p.menu - 0x90) != Some([0x8d, 0x41, 1])
        || copy::<7>(base + p.menu - 0xb0 + 13) != Some(stride)
    {
        return Err("Classic menu unavailable: text lookup layout mismatch\n");
    }
    Ok(())
}

/// # Safety
/// The caller owns initialization on a loaded module that stays resident.
pub unsafe fn install(base: usize, p: crate::profiles::Screen) -> &'static str {
    if let Err(reason) = layout(base, p) {
        return reason;
    }
    let sites = [p.menu, p.menu - 0xd0, p.lookup].map(|offset| (base + offset) as *mut c_void);
    let callbacks = [
        show as *mut c_void,
        hide as *mut c_void,
        if p.line == 33 {
            lookup::<33> as *mut c_void
        } else {
            lookup::<32> as *mut c_void
        },
    ];
    let rollback = |count: usize| {
        for &address in sites[..count].iter().rev() {
            let _ = unsafe { MinHook::remove_hook(address) };
        }
    };
    for (i, &address) in sites.iter().enumerate() {
        let Ok(next) = (unsafe { MinHook::create_hook(address, callbacks[i]) }) else {
            rollback(i);
            return "Classic menu unavailable: callback already owned\n";
        };
        ORIGINAL[i].store(next, Ordering::Release);
    }
    for address in sites {
        if unsafe { MinHook::enable_hook(address) }.is_err() {
            rollback(sites.len());
            return "Classic menu unavailable: callback activation failed\n";
        }
    }
    crate::native::screen_text_available();
    "Classic menu: active field lookup\n"
}

#[cfg(test)]
pub fn check_layout(base: usize, p: crate::profiles::Screen) {
    layout(base, p).unwrap();
    let sites = [p.menu, p.menu - 0xd0, p.lookup].map(|offset| (base + offset) as *mut c_void);
    unsafe {
        // A conflict at the last site must release the first two, leaving
        // the existing owner intact and all three sites reusable.
        MinHook::create_hook(
            sites[2],
            if p.line == 33 {
                lookup::<33> as *mut c_void
            } else {
                lookup::<32> as *mut c_void
            },
        )
        .unwrap();
        assert!(install(base, p).contains("already owned"));
        MinHook::remove_hook(sites[2]).unwrap();
        assert!(install(base, p).contains("active"));
        for address in sites.into_iter().rev() {
            MinHook::remove_hook(address).unwrap();
        }
    }
    layout(base, p).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(menu: &[u8]) -> [u8; 1026] {
        let mut pool = [0; 1026];
        pool[0x400] = 17;
        pool[17 * 4..18 * 4].copy_from_slice(&(menu.as_ptr() as usize).to_le_bytes());
        pool[0x200 + 17 * 4] = 1;
        pool
    }

    #[test]
    fn r3_menu_lookup_keeps_all_pointers_distinct_and_originals_unchanged() {
        verify_fields::<32>();
        verify_fields::<33>();
    }

    fn verify_fields<const LINE: usize>() {
        let mut menu = [0; 979];
        menu[1 + SLOTS * LINE + 16] = 2;
        for line in menu[1..1 + SLOTS * LINE].chunks_exact_mut(LINE) {
            line[..4].copy_from_slice(b"Same");
        }
        let original = menu;
        let pool = pool(&menu);
        let mut pointers = Vec::new();
        for i in 0..SLOTS {
            let (key, expected) = match i {
                0 => ("HED".to_owned(), Field::MenuTitle),
                25 => ("RW1".to_owned(), Field::MenuHeader(0)),
                26 => ("RW2".to_owned(), Field::MenuHeader(1)),
                _ => {
                    let row = (i - 1) as u8 / 2;
                    let column = (i - 1) as u8 % 2;
                    (format!("{column}{row:02}"), Field::MenuCell { row, column })
                }
            };
            let name = std::ffi::CString::new(key).unwrap();
            let text = menu.as_ptr() as usize + 1 + i * LINE;
            let result = resolve::<LINE>(
                pool.as_ptr() as usize,
                name.as_ptr() as usize,
                text,
                |field, bytes, out| {
                    assert_eq!(field, expected);
                    assert_eq!(bytes, b"Same");
                    assert_eq!(out.len(), LINE);
                    out[0] = b'A' + i as u8;
                    true
                },
            )
            .unwrap();
            pointers.push(result);
        }
        for (i, result) in pointers.into_iter().enumerate() {
            assert_eq!(copy::<2>(result as usize), Some([b'A' + i as u8, 0]));
        }
        assert_eq!(menu, original);
    }

    #[test]
    fn r3_menu_rejects_mismatched_keys_hidden_slots_and_unterminated_text() {
        let mut menu = [0; 952];
        menu[0x371] = 1;
        menu[1..33].fill(b'X');
        menu[33] = b'A';
        let mut owner = pool(&menu);
        let base = menu.as_ptr() as usize;
        let rejected = |pool: &[u8], key: &[u8; 4], text| {
            assert!(
                resolve::<LINE>(
                    pool.as_ptr() as usize,
                    key.as_ptr() as usize,
                    text,
                    |_, _, _| panic!()
                )
                .is_none()
            );
        };
        rejected(&owner, b"HED\0", base + 1);
        rejected(&owner, b"HED\0", base + 33);
        rejected(&owner, b"000\0", base + 34);
        rejected(&owner, b"001\0", base + 97);
        rejected(&owner, b"100\0", base + 65);
        rejected(&owner, b"RW2\0", base + 833);
        rejected(&owner, b"012\0", base + 801);
        rejected(&owner, b"000x", base + 33);
        rejected(&owner, b"000\0", 0);
        for ready in [false, true] {
            assert!(
                resolve::<LINE>(
                    owner.as_ptr() as usize,
                    b"000\0".as_ptr() as usize,
                    base + 33,
                    |_, _, out| {
                        out.fill(b'X');
                        ready
                    }
                )
                .is_none()
            );
        }
        owner[0x400] = 128;
        rejected(&owner, b"000\0", base + 33);
        owner[0x400] = 17;
        owner[0x200 + 17 * 4] = 0;
        rejected(&owner, b"000\0", base + 33);
    }
}
