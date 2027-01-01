//! Collect original display text independently of translation and cache hits.
//! The draw thread only admits bounded copies. Parsing runs on the session thread.
use super::{Document, Page, STATE};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

static PAGE: AtomicU32 = AtomicU32::new(0);

pub(super) fn configure(page: Option<Page>) {
    PAGE.store(page.map_or(0, |p| p as u32 + 1), Ordering::Release);
}

pub(crate) fn listening() -> bool {
    PAGE.load(Ordering::Acquire) != 0
}

#[derive(Clone)]
pub(super) struct Source {
    pub surface: u16,
    epoch: u64,
    bytes: Arc<[u8]>,
    page: Page,
    first: Instant,
    taken: bool,
}

impl Source {
    pub fn text(&self) -> Option<String> {
        let doc = Document::new(&self.bytes, self.page, &[]).ok()?;
        let text = crate::online::visible_document(&doc)?;
        Document::commands_in(&text).next()?;
        Some(text)
    }
}

#[derive(Default)]
pub(super) struct Sources(VecDeque<Source>);
impl Sources {
    fn push(&mut self, epoch: u64, surface: u16, bytes: &[u8], page: Page, now: Instant) {
        if self.0.iter().rev().any(|s| s.epoch == epoch && s.surface == surface && s.page == page
            && s.bytes.as_ref() == bytes && now.saturating_duration_since(s.first) < Duration::from_secs(90))
        {
            return;
        }
        if self.0.len() >= crate::client::KEEP { self.0.pop_front(); }
        self.0.push_back(Source { surface, epoch, bytes: bytes.into(), page, first: now, taken: false });
    }

    pub fn take(&mut self, epoch: u64, now: Instant) -> Vec<Source> {
        // Give the surface's normal translation request first claim. Cached,
        // disabled and local translations then use the collection-only queue.
        self.0.retain(|s| s.epoch == epoch && now.saturating_duration_since(s.first) < Duration::from_secs(90));
        self.0.iter_mut().filter(|s| !s.taken
            && now.saturating_duration_since(s.first) >= Duration::from_millis(350))
            .map(|s| { s.taken = true; s.clone() }).collect()
    }
}

pub(crate) fn observe(surface: u16, raw: &[u8], page: Option<Page>) {
    let active = PAGE.load(Ordering::Acquire);
    if active == 0 || !crate::contract::incoming_surface(surface)
        || raw.len() > 8192 || !raw.contains(&b'/') || raw.contains(&0)
    {
        return;
    }
    let Some(page) = page.or_else(|| Page::ALL.get((active - 1) as usize).copied()) else { return };
    if let Ok(mut state) = STATE.try_lock() && state.book.enabled {
        let epoch = state.epoch;
        state.sources.push(epoch, surface, raw, page, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_label_translation_still_uses_the_standalone_dictionary_queue() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = std::path::Path::new("target");
        crate::dictionary::preview(root, 70, || {
            let (worker, requests, _replies) = crate::service::tests::ready_llm(512);
            let epoch = {
                let mut state = STATE.lock().unwrap();
                state.book.engine = 2;
                state.epoch
            };
            let mut listener = super::super::Listener {
                scope: (epoch, 1, 2), worker: Some(worker), ..Default::default()
            };
            let tick = |l: &mut super::super::Listener| l.tick(root, 1, &[], &[], Page::Utf8, false, None);
            tick(&mut listener);
            let raw = b"Usa /adquirirlicencia, /pagardeposito o /registrarveh";
            let mut output = [0xaa; 256];
            crate::surfaces::configure(0, Page::Utf8 as u32);
            for _ in 0..3 {
                let len = unsafe { crate::surfaces::world_text_utf8(
                    8, raw.as_ptr(), raw.len() as u32, output.as_mut_ptr(), 256, 0xffffff,
                ) };
                assert_eq!(len, 0);
                assert_eq!(output, [0xaa; 256]);
            }
            let start = Instant::now();
            let batch: crate::contract::Batch = loop {
                tick(&mut listener);
                if let Ok((line, ..)) = requests.try_recv() {
                    break serde_json::from_str(&line).unwrap();
                }
                assert!(start.elapsed() < Duration::from_secs(3));
                std::thread::sleep(Duration::from_millis(5));
            };
            configure(None);
            assert_eq!(batch.surface, 512);
            assert_eq!(batch.items, [std::str::from_utf8(raw).unwrap()]);
            assert_eq!(batch.dictionary, ["/adquirirlicencia", "/pagardeposito", "/registrarveh"]);
            assert!(requests.try_recv().is_err());
            1
        });
    }

    #[test]
    fn collection_only_keeps_quoted_names_and_their_context() {
        let now = Instant::now();
        let mut sources = Sources::default();
        sources.push(1, 1, b"Confirm with (/accept)", Page::Utf8, now);
        sources.push(1, 1, b"Error: ({FF0000}/typo{FFFFFF}). Try /help.", Page::Utf8, now);
        let rows = sources.take(1, now + Duration::from_secs(1));
        assert_eq!(rows[0].text().as_deref(), Some("Confirm with (/accept)"));
        let original = rows[1].text().unwrap();
        assert_eq!(original, "Error: (/typo). Try /help.");
        assert_eq!(Document::commands_in(&original).collect::<Vec<_>>(), ["/typo", "/help"]);
    }

    #[test]
    fn collect_only_uses_visible_source_documents_and_forgets_the_old_server() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = std::path::Path::new("target");
        crate::dictionary::preview(root, 70, || {
            configure(Some(Page::Cp1252));
            let raw = Page::Cp1252.encode_display("Licencia: {FFFF00}/adquirirlicencia o /registrarveh en la estación", 256).unwrap();
            for surface in [1, 2, 4, 8, 16, 32, 256, 64, 128, 512, 0] {
                for _ in 0..3 { observe(surface, &raw, None); }
            }
            observe(16, b"100 km/h", None);
            observe(8, "Цвет /color".as_bytes(), Some(Page::Utf8));
            let mut state = STATE.lock().unwrap();
            let epoch = state.epoch;
            let now = Instant::now();
            assert!(state.sources.take(epoch, now).is_empty());
            let ready = now + Duration::from_secs(1);
            let rows = state.sources.take(epoch, ready);
            let texts: Vec<_> = rows.iter().filter_map(|s| Some((s.surface, s.text()?))).collect();
            assert_eq!(texts.iter().map(|(s, _)| *s).collect::<Vec<_>>(), [1, 2, 4, 8, 16, 32, 256, 8]);
            assert_eq!(texts[0].1, "Licencia: /adquirirlicencia o /registrarveh en la estación");
            assert_eq!(texts.last().unwrap().1, "Цвет /color");
            assert!(state.sources.take(epoch, ready).is_empty());
            drop(state);
            observe(8, b"Another /later", None);
            configure(None);
            observe(16, b"Disabled /never", None);
            let mut state = STATE.lock().unwrap();
            assert_eq!(state.sources.0.len(), 10);
            assert!(state.sources.take(epoch + 1, ready).is_empty());
            1
        });
    }
}
