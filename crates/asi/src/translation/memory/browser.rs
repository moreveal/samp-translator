//! Local cache inspection. Disk reads run on the existing I/O thread.
//! The menu receives a bounded snapshot and acts on stable IDs.
use super::{Key, MENU, NEXT, Ordering, Ticket, VecDeque};

pub(super) const LIMIT: usize = 24;
#[derive(Clone)]
pub(super) struct Row {
    pub(super) key: Key,
    bound: Key,
    doc: Key,
    id: u64,
    pub(super) source: String,
    text: String,
    replay: Option<std::sync::Arc<super::Replay>>,
    sample: bool,
}
fn clean(value: &str) -> String {
    let mut text = if value.contains('\x1f') {
        crate::alignment::decode(value, 256)
            .map(|runs| runs.into_iter().map(|(_, s)| s).collect())
            .unwrap_or_else(|| value.replace('\x1f', " "))
    } else {
        value.to_owned()
    };
    if text.len() > 2044 {
        text.truncate(text.floor_char_boundary(2044));
        text.push('…');
    }
    text.replace(['\n', '\t', '\r', '\0'], " ")
}
impl Ticket {
    pub(crate) fn offer(self, source: &str, text: &str, bound: Ticket) {
        if self.epoch == 0 || source.len() > 512 {
            return;
        }
        let Ok(mut m) = MENU.try_lock() else { return };
        if m.session == 0 {
            return;
        }
        let b = &mut m.browser;
        if b.pending.is_none() && b.recent.iter().any(|r| r.key == self.key && r.bound == bound.key) {
            return;
        }
        let replay = super::FRAME.with_borrow(|f| f.map(|frame| std::sync::Arc::new(super::Replay {
            frame, ticket: self, bound: bound.key, query: source.to_owned(),
        })));
        if b.pending.is_some_and(|(key, doc)| {
            doc == self.doc
                && (key == self.key || self.corrected())
                && super::with(|s| s.repeat.is_none()).unwrap_or(false)
        }) {
            let (prior, _) = b.pending.take().unwrap();
            b.recent.retain(|r| r.key != prior);
            if let Some(row) = b.rows.iter_mut().find(|r| r.key == prior) {
                row.key = self.key;
                row.bound = bound.key;
                row.text = clean(text);
                row.replay = replay.clone();
            }
        }
        if b.recent
            .iter()
            .any(|r| r.key == self.key && r.bound == bound.key)
        {
            return;
        }
        b.recent.retain(|r| r.key != self.key);
        if b.recent.len() >= 32 {
            b.recent.pop_back();
        }
        b.recent.push_front(Row {
            key: self.key,
            bound: bound.key,
            doc: self.doc,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            source: clean(&crate::online::visible_key(source)),
            text: clean(text),
            replay,
            sample: false,
        });
    }
}
pub(super) struct Request {
    token: u64,
    pub(super) offset: usize,
    query: String,
    recent: VecDeque<Row>,
}
impl Request {
    pub(super) fn accepts(&self, key: &Key, source: &str, value: &str) -> bool {
        self.query.is_empty()
            || source.to_lowercase().contains(&self.query)
            || value.to_lowercase().contains(&self.query)
            || self
                .recent
                .iter()
                .any(|r| r.bound == *key && r.source.to_lowercase().contains(&self.query))
    }
    pub(super) fn row(&self, key: Key, original: &str, value: &str) -> Row {
        if let Some(r) = self.recent.iter().find(|r| r.bound == key) {
            let mut row = r.clone();
            row.text = clean(value);
            return row;
        }
        let example = original
            .is_empty()
            .then(|| serde_json::from_str::<[String; 2]>(value).ok())
            .flatten();
        let sample = example.is_some();
        let (source, text) = example
            .map(|[s, t]| (clean(&crate::online::visible_key(&s)), clean(&t)))
            .unwrap_or_else(|| (clean(original), clean(value)));
        Row {
            key,
            bound: key,
            doc: [0; 32],
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            source,
            text,
            replay: None,
            sample,
        }
    }
    pub(super) fn finish(self, rows: Vec<Row>) {
        if let Ok(mut m) = MENU.lock()
            && m.browser.token == self.token
        {
            m.browser.rows = rows;
            m.browser.loading = false;
        }
    }
}

#[derive(Default)]
pub(super) struct Browser {
    pub(super) recent: VecDeque<Row>,
    pub(super) request: Option<Request>,
    pub(super) remove: Option<(Key, Key)>,
    pending: Option<(Key, Key)>,
    token: u64,
    rows: Vec<Row>,
    loading: bool,
}
impl Browser {
    pub(super) const fn new() -> Self {
        Self {
            recent: VecDeque::new(),
            request: None,
            remove: None,
            token: 0,
            pending: None,
            rows: Vec::new(),
            loading: false,
        }
    }
    pub(super) fn cancel_retry(&mut self) {
        self.pending = None;
    }
    pub(super) fn forget(&mut self, key: Key, bound: Key) {
        if self.pending.is_some_and(|(k, _)| k == key) {
            self.pending = None;
        }
        self.recent.retain(|r| r.key != key && r.bound != bound);
        self.rows.retain(|r| r.key != key && r.bound != bound);
    }
    fn select(&mut self, saved: bool, page: u32, query: String) {
        self.token = NEXT.fetch_add(1, Ordering::Relaxed);
        self.loading = saved;
        self.rows.clear();
        let req = Request {
            token: self.token,
            offset: page as usize * LIMIT,
            query: query.to_lowercase(),
            recent: self.recent.clone(),
        };
        self.request = if saved {
            Some(req)
        } else {
            self.rows = req
                .recent
                .iter()
                .filter(|r| req.accepts(&r.bound, &r.source, &r.text))
                .skip(req.offset)
                .take(LIMIT + 1)
                .cloned()
                .collect();
            None
        };
    }
}

#[repr(C)]
struct Item {
    id: u64,
    flags: u32,
    source: [u8; 2048],
    text: [u8; 2048],
}
#[unsafe(no_mangle)]
unsafe extern "C" fn cache_view(
    op: u32,
    page: u32,
    query: *const std::ffi::c_char,
    items: *mut Item,
    id: u64,
) -> u32 {
    let Ok(mut m) = MENU.try_lock() else { return 0 };
    if m.session == 0 {
        return 0;
    }
    match op {
        0 => return 1 | (u32::from(m.assisted) << 1) | (u32::from(m.expired) << 2),
        1 | 2 if !query.is_null() => {
            let q = unsafe { std::ffi::CStr::from_ptr(query) }
                .to_string_lossy()
                .into_owned();
            if op == 2 && m.stats[0] == 0 {
                return 0;
            }
            m.browser.select(op == 2, page, q);
            m.expired = false;
        }
        3 | 4 => {
            let Some(r) = m.browser.rows.iter().find(|r| r.id == id).cloned() else {
                return 0;
            };
            if op == 3 && let Some(replay) = r.replay {
                m.browser.pending = Some((r.key, r.doc));
                m.choice = Some(replay);
                m.expired = false;
            } else if op == 4 && m.browser.remove.is_none() {
                m.browser.remove = Some((r.key, r.bound));
            } else {
                return 0;
            }
            return 1;
        }
        5 => {}
        _ => return 0,
    }
    if m.browser.loading || m.browser.remove.is_some() {
        return 2;
    }
    if items.is_null() {
        return 0;
    }
    for (i, r) in m.browser.rows.iter().take(LIMIT).enumerate() {
        let dest = unsafe { &mut *items.add(i) };
        dest.id = r.id;
        dest.flags = u32::from(r.replay.is_some()) | (u32::from(r.sample) << 1);
        for (out, s) in [(&mut dest.source, &r.source), (&mut dest.text, &r.text)] {
            out[..s.len()].copy_from_slice(s.as_bytes());
            out[s.len()] = 0;
        }
    }
    1 | ((m.browser.rows.len() as u32) << 8)
}

#[cfg(test)]
pub(in crate::memory) mod tests {
    use super::super::{
        Lookup, disk,
        tests::{attach, seed, wait_until},
        tick, with,
    };
    use super::*;
    use std::{ffi::CString, ptr};
    fn choose(op: u32, id: u64) -> bool {
        unsafe { cache_view(op, 0, ptr::null(), ptr::null_mut(), id) == 1 }
    }
    pub(in crate::memory) fn retry(text: &str) {
        let mut m = MENU.lock().unwrap();
        m.browser.select(false, 0, String::new());
        let id = m
            .browser
            .rows
            .iter()
            .find(|row| row.source == text)
            .unwrap()
            .id;
        drop(m);
        assert!(choose(3, id));
    }
    pub(in crate::memory) fn displayed(text: &str) -> bool {
        MENU.lock()
            .unwrap()
            .browser
            .rows
            .iter()
            .any(|r| r.text == text)
    }
    fn saved(q: &str) -> Vec<Item> {
        let q = CString::new(q).unwrap();
        let mut rows: Vec<Item> = (0..LIMIT)
            .map(|_| Item {
                id: 0,
                flags: 0,
                source: [0; 2048],
                text: [0; 2048],
            })
            .collect();
        let start = unsafe { cache_view(2, 0, q.as_ptr(), rows.as_mut_ptr(), 0) };
        assert_eq!(start, 2);
        wait_until(|| !MENU.lock().unwrap().browser.loading);
        let state = unsafe { cache_view(5, 0, ptr::null(), rows.as_mut_ptr(), 0) };
        rows.truncate((state >> 8) as usize);
        rows
    }
    #[test]
    fn originals_survive_restart_and_are_searchable_without_model_help() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let [dir, _] = disk::test_dirs();
        let session = attach(&dir);
        assert!(!crate::memory::assisted());
        let doc = samp_text::Document::new(b"Puerto del Sur", samp_text::Page::Utf8, &[]).unwrap();
        let frame = crate::memory::frame(8, &doc, None, false);
        let source = "Puerto del Sur";
        let t = crate::memory::ticket(&[7; 32], true, None, source).unwrap();
        t.record(source, "Южный порт", false);
        drop(frame);
        drop(session);
        let next = attach(&dir);
        let rows = saved("PUERTO");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].source.starts_with(b"Puerto del Sur\0"));
        assert!(rows[0].text.starts_with("Южный порт\0".as_bytes()));
        assert!(!choose(3, rows[0].id));
        let by_target = saved("ПОРТ");
        assert_eq!(by_target.len(), 1);
        assert!(choose(4, by_target[0].id));
        tick();
        drop(next);
        let _last = attach(&dir);
        assert!(saved("puerto").is_empty());
        assert!(saved("порт").is_empty());
    }
    #[test]
    fn search_then_forget_one_saved_translation_survives_restart() {
        let _guard = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let [dir, _] = disk::test_dirs();
        let first = [5; 32];
        let second = [6; 32];
        seed(&dir, first, "Северные ворота");
        seed(&dir, second, "Южный порт");
        let session = attach(&dir);
        let entries = saved("ВОРОТА");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].source[0], 0);
        assert!(!choose(3, entries[0].id));
        assert_eq!(saved("порт").len(), 1);
        assert!(!choose(4, entries[0].id));
        let current = saved("Северные");
        assert!(choose(4, current[0].id));
        tick();
        assert!(matches!(with(|s| s.lookup(first)), Some(Lookup::Miss)));
        assert_eq!(saved("").len(), 1);
        drop(session);
        let _next = attach(&dir);
        assert!(saved("ворота").is_empty());
        assert_eq!(saved("порт").len(), 1);
        assert!(!choose(4, current[0].id));
    }
}
