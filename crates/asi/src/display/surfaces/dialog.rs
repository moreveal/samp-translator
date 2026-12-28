//! A list is observed only from an owned DXUT draw. Copy the static body,
//! never the editor, and keep native measurement responsible for each draw.
use super::*;
use crate::contract::{Field, Role};
use std::sync::atomic::AtomicBool;

// Wait for the buttons and caption observed later in this same DXUT pass.
pub(super) static DRAWING: AtomicBool = AtomicBool::new(false);

#[unsafe(no_mangle)]
extern "C" fn dialog_drawing(drawing: bool) {
    DRAWING.store(drawing, Ordering::Release);
}

#[derive(Default)]
pub(super) struct Window {
    body: Vec<u8>,
    id: i32,
    style: i32,
    fields: HashMap<Arc<[u8]>, Field>,
}

impl Window {
    pub fn len(&self) -> usize {
        self.fields.len()
    }
    pub fn field(&self, raw: &[u8]) -> Option<Field> {
        self.fields.get(raw).copied()
    }

    fn parse(id: i32, style: i32, body: &[u8]) -> (Self, Vec<Arc<[u8]>>) {
        let mut doc = Self {
            id,
            style,
            body: body.to_vec(),
            ..Default::default()
        };
        let mut ordered = Vec::new();
        for (row, line) in body.split(|&v| v == b'\n').enumerate() {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            for (column, cell) in line.split(|&v| style != 2 && v == b'\t').enumerate() {
                if cell.is_empty() || doc.fields.contains_key(cell) {
                    continue;
                }
                let role = if row == 0 && style == 5 {
                    Role::Header
                } else {
                    Role::Cell
                };
                let key: Arc<[u8]> = cell.into();
                doc.fields.insert(
                    key.clone(),
                    Field {
                        document: 0,
                        role,
                        row,
                        column,
                    },
                );
                ordered.push(key);
            }
        }
        (doc, ordered)
    }
}

impl Queue {
    fn list(&mut self, id: i32, style: i32, body: &[u8], now: Instant) {
        if self.flags & 2 == 0 {
            return;
        }
        if self.window.id == id && self.window.style == style && self.window.body == body {
            for job in &mut self.pending {
                if job.kind == Surface::Dialog && self.window.fields.contains_key(&job.raw) {
                    job.seen = now;
                }
            }
            return;
        }
        let (window, ordered) = Window::parse(id, style, body);
        let header_changed = style == 5
            && self.window.body.split(|&v| v == b'\n').next() != body.split(|&v| v == b'\n').next();
        if self.window.id != id || self.window.style != style || header_changed {
            self.reset_dialog = true;
            self.ready.remove(&Surface::Dialog);
            self.ready_order
                .retain(|(kind, _)| *kind != Surface::Dialog);
            self.seen.retain(|row| row.kind != Surface::Dialog);
            dynamic::clear_route(Surface::Dialog);
        }
        self.pending.retain(|job| job.kind != Surface::Dialog);
        self.window = window;
        for raw in ordered {
            self.present_owned(Surface::Dialog, raw.as_ptr() as usize, &raw, 0, now);
        }
    }

    pub(super) fn note_control(&mut self, raw: &[u8], kind: i32) {
        let role = match kind {
            0x202 => Role::Title,
            0x302 => Role::Button,
            _ => return,
        };
        if self.window.fields.len() < crate::service::ANSWER_COUNT {
            self.window.fields.entry(raw.into()).or_insert(Field {
                document: 0,
                role,
                row: 0,
                column: 0,
            });
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn dialog_list(page: u32, id: i32, style: i32, body: *const u8, len: u32) {
    let body = match style {
        0 | 1 | 3 if len == 0 => &[][..],
        2 | 4 | 5 if !body.is_null() && (1..=4096).contains(&len) => unsafe {
            std::slice::from_raw_parts(body, len as usize)
        },
        _ => return,
    };
    if let Ok(mut q) = QUEUE.try_lock()
        && page == q.page
    {
        q.list(id, style, body, Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_partial_results_keep_the_original_pending_cells() {
        let _lock = super::super::tests::FIXTURE.lock().unwrap();
        let now = Instant::now();
        let mut q = Queue {
            flags: 2,
            page: 3,
            ..Default::default()
        };
        q.list(
            1,
            5,
            b"Category\tDetails\nGPS\tDestinations\nFAQ\tHelp",
            now,
        );
        let work = |q: &Queue, raw: &[u8]| {
            q.work(
                q.pending
                    .iter()
                    .find(|job| job.raw.as_ref() == raw)
                    .unwrap(),
            )
        };
        let gps = work(&q, b"Destinations");
        let faq = work(&q, b"Help");
        assert!(q.deliver(faq, Ready::Text("Ready".into())));
        assert_eq!(
            q.presentation(Surface::Dialog, b"Help", 0).as_deref(),
            Some("Ready")
        );
        assert!(
            q.presentation(Surface::Dialog, b"Destinations", 0)
                .is_none()
        );
        q.list(1, 5, b"New\tHeader\nGPS\tDestinations", now);
        assert!(!q.deliver(gps, Ready::Text("Stale".into())));
        assert!(
            q.presentation(Surface::Dialog, b"Destinations", 0)
                .is_none()
        );
    }

    #[test]
    fn window_keeps_native_columns_and_rejects_replaced_tickets() {
        let _lock = super::super::tests::FIXTURE.lock().unwrap();
        let mut q = Queue {
            flags: 2,
            ..Default::default()
        };
        let now = Instant::now();
        q.list(1, 5, b"Title\t\tHelp\r\nJobs\t\tWork\nJobs\t\tPay", now);
        assert_eq!(q.pending.len(), 5);
        assert_eq!(q.window.field(b"Help").unwrap().role, Role::Header);
        assert_eq!(q.window.field(b"Work").unwrap().column, 2);
        let old = q.front_work().unwrap();
        q.list(2, 5, b"Title\tInfo", now);
        assert!(!q.deliver(old, Ready::Text("old".into())));
        assert_eq!(q.pending.len(), 2);
        let pending = q.front_work().unwrap();
        q.list(3, 3, b"", now);
        assert!(q.pending.is_empty() && q.window.fields.is_empty());
        assert!(!q.deliver(pending, Ready::Text("old list".into())));
    }
}
