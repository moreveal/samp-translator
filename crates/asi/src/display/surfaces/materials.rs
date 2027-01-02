//! The game owns each object and its original texture. Only immutable source
//! bytes enter the worker. The render thread owns every translated texture.
use super::{QUEUE, Surface, write_display};
use crate::native::DisplayEvent;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) const OBJECT_TEXT: u32 = 4096;
const MAX_BYTES: usize = 2048;

// All writers hold QUEUE. Publish the evidence, enable bit and revision as
// one snapshot so the very first texture bind never waits for the worker.
// Bits 1..4 store Page::ALL index + 1. Zero means no trusted decoder.
const _: () = assert!(samp_text::Page::ALL.len() <= 15);
const STEP: u32 = 1 << 5;
static STATE: AtomicU32 = AtomicU32::new(0);

fn source_page(state: u32) -> Option<samp_text::Page> {
    let code = (state >> 1) & 15;
    samp_text::Page::ALL.get(code.checked_sub(1)? as usize).copied()
}

pub(super) fn configure(flags: u32, trusted: Option<samp_text::Page>) {
    let generation = (STATE.load(Ordering::Relaxed) & !(STEP - 1)).wrapping_add(STEP);
    let code = trusted.map_or(0, |p| p as u32 + 1);
    STATE.store(
        generation | (code << 1) | u32::from(flags & OBJECT_TEXT != 0),
        Ordering::Release,
    );
}

pub(super) fn invalidate(flags: u32) {
    configure(flags, source_page(STATE.load(Ordering::Relaxed)));
}

pub(crate) fn set_material_input(trusted: Option<samp_text::Page>) {
    if source_page(STATE.load(Ordering::Acquire)) == trusted {
        return;
    }
    if let Ok(q) = QUEUE.lock() {
        let trusted = trusted.filter(|p| *p as u32 == q.page);
        if source_page(STATE.load(Ordering::Relaxed)) != trusted {
            configure(q.flags, trusted);
        }
    }
}

// Decode only the verified original. No dictionary, request, model preview
// or dependency on Windows' ANSI code page is allowed on the first bind.
#[unsafe(no_mangle)]
unsafe extern "C" fn material_source(
    source: *const u8,
    len: u32,
    out: *mut u8,
    capacity: u32,
    epoch: u32,
) -> u32 {
    if source.is_null() || out.is_null() || !(1..=MAX_BYTES as u32).contains(&len)
        || capacity < 2 || epoch & 1 == 0 || STATE.load(Ordering::Acquire) != epoch
    {
        return 0;
    }
    let Some(page) = source_page(epoch) else { return 0 };
    let bytes = unsafe { std::slice::from_raw_parts(source, len as usize) };
    if bytes.is_ascii() || bytes.contains(&0) {
        return 0;
    }
    let Ok(text) = page.decode(bytes) else { return 0 };
    if text.len() > 4096 || text.contains('\u{fffd}')
        || text.chars().any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
        || page.encode_display(&text, MAX_BYTES).as_deref() != Ok(bytes)
        || STATE.load(Ordering::Acquire) != epoch
    {
        return 0;
    }
    unsafe { write_display(text.as_bytes(), out, capacity) }
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn material_epoch() -> u32 {
    let state = STATE.load(Ordering::Acquire);
    // Keep the native source callback available for collection. The translation
    // gate below still prevents any texture change while display is disabled.
    if state & 1 != 0 { state } else if crate::dictionary::listening() || super::observations::listening() { state.max(2) } else { 0 }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn material_translate(
    source: *const u8,
    len: u32,
    out: *mut u8,
    capacity: u32,
    rgb: u32,
) -> u32 {
    if source.is_null() || out.is_null() || !(1..=MAX_BYTES as u32).contains(&len) || capacity < 2 {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(source, len as usize) };
    if bytes.contains(&0) {
        return 0;
    }
    crate::dictionary::observe(256, bytes, None);
    let (text, epoch, original_utf8) = {
        let Ok(mut q) = QUEUE.try_lock() else {
            return 0;
        };
        q.collect_draw(Surface::Material, bytes);
        let epoch = material_epoch();
        if epoch == 0 || q.flags & OBJECT_TEXT == 0 {
            return 0;
        }
        // A material has no chat owner or outgoing echo to match.
        DisplayEvent::MaterialObserved.record();
        let original_utf8 = (q.page == samp_text::Page::Utf8 as u32 && !bytes.is_ascii())
            .then(|| std::str::from_utf8(bytes).ok()).flatten();
        let text = match q.cached_presentation(Surface::Material, bytes, rgb) {
            Some(text) => text,
            // A pending preview must never occupy the final texture slot.
            // A completed untranslated UTF-8 sign still needs a Unicode font.
            None if matches!(q.result(Surface::Material, bytes),
                Some(super::Ready::Styled(crate::pipeline::Output::Failed))) => {
                let Some(text) = original_utf8 else { return 0 };
                text.to_owned()
            }
            None => return 0,
        };
        (text, epoch, original_utf8.is_some())
    };
    // The owning adapter retains the stock Create path for ASCII. Other
    // results go to an offscreen texture of the original size in UTF-8.
    let limit = MAX_BYTES.min(capacity as usize - 1);
    let encoded = text.into_bytes();
    if encoded.len() > limit || (encoded == bytes && !original_utf8) || epoch != material_epoch() {
        return 0;
    }
    if encoded != bytes { DisplayEvent::MaterialTranslated.record(); }
    unsafe { write_display(&encoded, out, capacity) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::online::Changes;
    use crate::pipeline::{Output, Part};
    use crate::surfaces::{
        Ready, configure, invalidate_routes, publish, tests::FIXTURE, tick, update_flags,
    };
    use samp_text::{Kind, Page};
    use std::time::{Duration, Instant};

    fn request(input: &[u8], out: &mut [u8], color: u32) -> usize {
        unsafe {
            material_translate(
                input.as_ptr(),
                input.len() as u32,
                out.as_mut_ptr(),
                out.len() as u32,
                color,
            ) as usize
        }
    }

    #[test]
    fn first_material_bind_uses_a_trusted_source_even_when_the_worker_is_locked() {
        let _lock = FIXTURE.lock().unwrap();
        let original = |raw: &[u8], data: &mut [u8], epoch| unsafe {
            material_source(raw.as_ptr(), raw.len() as u32, data.as_mut_ptr(), data.len() as u32, epoch)
                as usize
        };
        let mut data = [0xac; 128];
        for (page, value) in [
            (Page::Cp1251, "Вокзал"),
            (Page::Cp936, "{FFFFFF}车站"),
            (Page::Cp932, "駅\n24"),
            (Page::Utf8, "🚌 محطة"),
        ] {
            let raw = page.encode_display(value, MAX_BYTES).unwrap();
            configure(OBJECT_TEXT, page as u32);
            let provisional = material_epoch();
            assert_eq!(original(&raw, &mut data, provisional), 0);
            set_material_input(Some(page));
            let epoch = material_epoch();
            assert_ne!(epoch, provisional);
            set_material_input(Some(page));
            assert_eq!(material_epoch(), epoch);
            assert_eq!(original(&raw, &mut data, provisional), 0);
            assert_eq!(original(&raw, &mut data[..value.len()], epoch), 0);
            for invalid in [b"Only ASCII".as_slice(), b"\x1f\xf4", b"\0\xff"] {
                assert_eq!(original(invalid, &mut data, epoch), 0);
            }
            if page == Page::Utf8 {
                assert_eq!(original(&[0x80], &mut data, epoch), 0);
            }
            assert_eq!(data, [0xac; 128]);
            {
                let queue = QUEUE.lock().unwrap();
                let n = original(&raw, &mut data, epoch);
                assert_eq!(n, value.len());
                assert_eq!(&data[..n], value.as_bytes());
                assert_eq!(data[n], 0);
                assert!(queue.pending.is_empty());
            }
            data.fill(0xac);
            assert_eq!(request(&raw, &mut data, 0), 0);
            let work = QUEUE.lock().unwrap().front_work().unwrap();
            assert!(!publish(Output::Preview("Draft".into()), work));
            assert_eq!(request(&raw, &mut data, 0), 0);
            assert_eq!(original(&raw, &mut data, epoch), value.len());
            assert_eq!(&data[..value.len()], value.as_bytes());
            data.fill(0xac);
            update_flags(0);
            assert_eq!(original(&raw, &mut data, epoch), 0);
            update_flags(OBJECT_TEXT);
            assert_eq!(original(&raw, &mut data, epoch), 0);
            assert_eq!(original(&raw, &mut data, material_epoch()), value.len());
            set_material_input(None);
            data.fill(0xac);
            assert_eq!(original(&raw, &mut data, material_epoch()), 0);
        }
        configure(0, 0);
    }

    #[test]
    #[ignore = "requires a Direct3D 9 device and D3DX9"]
    fn first_material_bind_matches_the_source_and_swaps_only_when_ready() {
        crate::verified_fixture_fonts();
        use std::os::windows::ffi::OsStrExt;
        unsafe extern "C" {
            fn st_check_first_sign(path: *const u16, step: extern "C" fn(u32) -> bool) -> i32;
        }
        extern "C" fn step(stage: u32) -> bool {
            match stage {
                0 => {
                    crate::surfaces::configure_session(
                        OBJECT_TEXT, Page::Cp1251 as u32, Some(Page::Cp1251),
                    );
                }
                1 => {
                    let Ok(mut q) = QUEUE.lock() else { return false };
                    let Some(job) = q.front_work() else { return false };
                    if q.pending.len() != 1 || job.kind != Surface::Material
                        || job.raw.as_ref() != b"\xc2\xee\xea\xe7\xe0\xeb"
                    {
                        return false;
                    }
                    return q.deliver(job, Ready::Text("车站".into()));
                }
                2 => configure(0, 0),
                _ => return false,
            }
            true
        }
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/preview");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("gpu-first-sign.bmp");
        let path: Vec<_> = file.as_os_str().encode_wide().chain([0]).collect();
        let ok = unsafe { st_check_first_sign(path.as_ptr(), step) };
        configure(0, 0);
        assert_eq!(ok, 1, "negative result is the line in fixture/material.inl");
        let bmp = std::fs::read(file).unwrap();
        assert_eq!(bmp.len(), 54 + 568 * 256 * 4);
        let mut changed = 0;
        for y in 16..80 {
            let at = |y: usize| {
                let i = 54 + (568 * y + 288) * 4;
                &bmp[i..i + 256 * 4]
            };
            assert_eq!(at(y), at(y + 80), "source changed on row {y}");
            changed += at(y).as_chunks::<4>().0.iter().zip(at(y + 160).as_chunks::<4>().0)
                .filter(|(l, r)| l != r).count();
        }
        assert!(changed > 100);
        println!("DX9 first sign stayed intact for 12 deferred frames and changed {changed} pixels on completion");
    }

    #[test]
    fn unicode_signs_keep_original_utf8_after_completion_and_reject_partial_buffers() {
        let _lock = FIXTURE.lock().unwrap();
        let raw = "Ticket 车站".as_bytes();
        let mut out = [0xac; 128];
        configure(OBJECT_TEXT, Page::Utf8 as u32);
        assert_eq!(request(raw, &mut out, 0), 0);
        let work = QUEUE.lock().unwrap().front_work().unwrap();
        assert!(!publish(Output::Preview("Draft".into()), work.clone()));
        assert_eq!(request(raw, &mut out, 0), 0);
        assert!(!publish(Output::Failed, work));
        assert_eq!(request(raw, &mut out[..raw.len()], 0), 0);
        assert_eq!(out, [0xac; 128]);
        assert_eq!(request(raw, &mut out, 0), raw.len());
        assert_eq!(&out[..raw.len()], raw);
        assert_eq!(out[raw.len()], 0);
        configure(OBJECT_TEXT, Page::Cp1251 as u32);
        out.fill(0xac);
        QUEUE.lock().unwrap().complete(Surface::Material, raw.to_vec(), Ready::Styled(Output::Failed));
        assert_eq!(request(raw, &mut out, 0), 0);
        assert_eq!(out, [0xac; 128]);
        let source = Page::Cp1251.encode_display("Вокзал", 128).unwrap();
        let value = "车站  مرحبا  👩‍🚀";
        QUEUE.lock().unwrap().complete(Surface::Material, source.clone(), Ready::Text(value.into()));
        assert_eq!(request(&source, &mut out[..value.len()], 0), 0);
        assert_eq!(out, [0xac; 128]);
        assert_eq!(request(&source, &mut out, 0), value.len());
        assert_eq!(&out[..value.len()], value.as_bytes());
        assert_eq!(out[value.len()], 0);
        assert_eq!(&source, b"\xc2\xee\xea\xe7\xe0\xeb");
        configure(0, 0);
    }

    #[test]
    fn material_requires_current_final_and_independent_route() {
        let _lock = FIXTURE.lock().unwrap();
        let raw = b"Station";
        let mut out = [0xac; 128];
        configure(4095, 3);
        assert_eq!(material_epoch(), 0);
        assert_eq!(request(raw, &mut out, 0), 0);
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        update_flags(OBJECT_TEXT | 8);
        let epoch = material_epoch();
        assert_ne!(epoch, 0);
        for bad in [b"".as_slice(), b"A\0B", &[b'x'; 2049]] {
            assert_eq!(request(bad, &mut out, 0), 0);
        }
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        for _ in 0..3 {
            assert_eq!(request(raw, &mut out, 0), 0);
        }
        let work = {
            let mut queue = QUEUE.lock().unwrap();
            assert_eq!(request(raw, &mut out, 0), 0);
            assert_eq!(queue.pending.len(), 1);
            let job = queue.front_work().unwrap();
            assert_eq!(job.kind.route(), 256);
            queue.complete(Surface::Label, raw.to_vec(), Ready::Text("Label".into()));
            job
        };
        assert!(!publish(Output::Preview("Draft".into()), work.clone()));
        assert_eq!(request(raw, &mut out, 0), 0);
        assert_eq!(out, [0xac; 128]);
        let answer = || {
            Output::Final(vec![
                Part {
                    kind: Kind::Text,
                    color: Some(0x12ab34),
                    text: "Exit".into(),
                },
                Part {
                    kind: Kind::Text,
                    color: None,
                    text: "\n2".into(),
                },
            ])
        };
        invalidate_routes(Changes(8 | 64));
        assert_eq!(material_epoch(), epoch);
        assert!(publish(answer(), work));
        assert_eq!(request(raw, &mut out[..8], 0), 0);
        assert_eq!(out, [0xac; 128]);
        let n = request(raw, &mut out, 0xabcdef);
        assert_eq!(&out[..=n], b"{12AB34}Exit{ABCDEF}\n2\0");
        invalidate_routes(Changes(256));
        assert_ne!(material_epoch(), epoch);
        assert_eq!(request(raw, &mut out, 0), 0);
        let old = QUEUE.lock().unwrap().front_work().unwrap();
        update_flags(8);
        assert_eq!(material_epoch(), 0);
        assert_eq!(request(raw, &mut out, 0), 0);
        update_flags(OBJECT_TEXT);
        assert_eq!(request(raw, &mut out, 0), 0);
        assert!(!publish(answer(), old));
        let old = QUEUE.lock().unwrap().front_work().unwrap();
        configure(OBJECT_TEXT, 0);
        assert_eq!(request(raw, &mut out, 0), 0);
        assert!(!publish(answer(), old));
        configure(0, 0);
    }

    #[test]
    #[ignore = "requires the installed ru-en CPU model"]
    fn material_worker_translates_legacy_server_bytes() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _lock = FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mode = crate::view::MODES
            .iter()
            .position(|m| m.0 == "ru-en")
            .unwrap();
        let mut service = crate::service::Service::installed(root.clone(), "ru-en").unwrap();
        let mut router = crate::language::Router::default();
        let mut reverse = None;
        let raw = Page::Cp1251.encode_display("Аэропорт\n24", 128).unwrap();
        let mut buf = [0; 128];
        configure(OBJECT_TEXT, 0);
        assert_eq!(request(&raw, &mut buf, 0), 0);
        let start = Instant::now();
        loop {
            assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
            tick(
                Page::Cp1251,
                mode,
                Some(&mut service),
                &root,
                &mut reverse,
                &mut router,
            );
            let n = request(&raw, &mut buf, 0);
            if n > 0 {
                let result = std::str::from_utf8(&buf[..n]).unwrap();
                assert!(result.to_lowercase().contains("airport"), "{result}");
                assert!(result.ends_with("\n24"), "{result}");
                assert_eq!(request(&raw, &mut buf, 0), n);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(QUEUE.lock().unwrap().pending.is_empty());
        configure(0, 0);
    }
}
