//! The game owns each object and its original texture. Only immutable source
//! bytes enter the worker. The render thread owns every translated texture.
use super::{QUEUE, Surface, local_page, write_display};
use crate::native::DisplayEvent;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) const OBJECT_TEXT: u32 = 4096;
const MAX_BYTES: usize = 2048;

// All writers hold QUEUE. A single atomic read also works during a draw
// while the worker is publishing an answer. Zero is reserved for disabled.
static STATE: AtomicU32 = AtomicU32::new(0);

pub(super) fn invalidate(flags: u32) {
    let generation = (STATE.load(Ordering::Relaxed) & !1).wrapping_add(2);
    STATE.store(
        generation | u32::from(flags & OBJECT_TEXT != 0),
        Ordering::Release,
    );
}

#[unsafe(no_mangle)]
pub(super) extern "C" fn material_epoch() -> u32 {
    let state = STATE.load(Ordering::Acquire);
    // Keep the native source callback available for collection. The translation
    // gate below still prevents any texture change while display is disabled.
    if state & 1 != 0 { state } else if crate::dictionary::listening() { state.max(2) } else { 0 }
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
    let (text, epoch) = {
        let Ok(mut q) = QUEUE.try_lock() else {
            return 0;
        };
        let epoch = material_epoch();
        if epoch == 0 || q.flags & OBJECT_TEXT == 0 {
            return 0;
        }
        // A material has no chat owner or outgoing echo to match.
        DisplayEvent::MaterialObserved.record();
        let Some(text) = q.cached_presentation(Surface::Material, bytes, rgb) else {
            return 0;
        };
        (text, epoch)
    };
    // The stock material manager calls DrawTextA. Never substitute question
    // marks, truncate tags or pass UTF-8 to a legacy Windows font.
    let limit = MAX_BYTES.min(capacity as usize - 1);
    let encoded = if text.is_ascii() {
        text.into_bytes()
    } else if let Some(data) = local_page().and_then(|p| p.encode_display(&text, limit).ok()) {
        data
    } else {
        DisplayEvent::MaterialRejected.record();
        return 0;
    };
    if encoded.len() > limit || encoded == bytes || epoch != material_epoch() {
        return 0;
    }
    DisplayEvent::MaterialTranslated.record();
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
