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

// Collect every field before the next worker poll. Keep the native window
// intact while any part is pending, including an isolated alignment retry.
pub(super) fn render_window(
    page: Page,
    svc: &mut Service,
    tasks: &mut Vec<(Work, Option<Field>)>,
) {
    use crate::pipeline::{Alignment, Engine};
    let kind = Surface::Dialog;
    if !tasks.iter().any(|(task, _)| task.kind == kind) {
        return;
    }
    svc.surface(kind.route());
    if svc.alignment() != Alignment::Llm {
        return;
    }
    let _scope = crate::memory::dialog(tasks.iter().filter(|(task, _)| task.kind == kind)
        .map(|(task, field)| (*field, task.raw.as_ref())));
    let mut completed = Vec::new();
    let mut pending = false;
    let saved = svc.field;
    tasks.retain(|(task, field)| {
        if task.kind != kind {
            return true;
        }
        svc.field = *field;
        let result = if let Some(view) = task.view.as_deref() {
            render(view, svc, kind.route(), false)
        } else if let Ok(doc) = kind.document(&task.raw, page) {
            render(&doc, svc, kind.route(), false)
        } else {
            Output::Failed
        };
        if let Some(value) = ready_output(result) {
            completed.push((task.clone(), value));
        } else {
            pending = true;
        }
        false
    });
    svc.field = saved;
    if pending {
        return;
    }
    let Ok(mut queue) = QUEUE.lock() else { return };
    if DRAWING.load(Ordering::Acquire)
        || queue.pending.iter().filter(|j| j.kind == kind).count() != completed.len()
        || completed.iter().any(|(task, _)| task.epoch != kind.epoch()
            || !queue.pending.iter().any(|job| Arc::ptr_eq(&job.raw, &task.raw)))
    {
        return;
    }
    for (task, value) in completed {
        queue.deliver(task, value);
    }
}

#[derive(Default)]
pub(super) struct Window {
    body: Vec<u8>,
    prompt: Option<(Instant, Vec<u8>)>,
    id: i32,
    style: i32,
    fields: HashMap<Arc<[u8]>, Field>,
}

impl Window {
    pub(super) fn prompt(&self, page: Page) -> Option<String> {
        let (seen, raw) = self.prompt.as_ref()?;
        (seen.elapsed() < Duration::from_secs(1))
            .then(|| page.decode(raw).ok())
            .flatten()
    }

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
        self.password_dialog = style == 3;
        self.dialog_body = !body.is_empty();
        if !self.password_dialog {
            self.collect_draw(Surface::Dialog, body);
        }
        let prompt = (style == 1 && !body.is_empty()).then(|| (now, body.to_owned()));
        self.window.prompt = prompt;
        let body = if matches!(style, 0 | 1) { &[][..] } else { body };
        if matches!(style, 2 | 4 | 5) {
            crate::dictionary::observe(2, body, Page::ALL.get(self.page as usize).copied());
        }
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
        let (mut window, ordered) = Window::parse(id, style, body);
        window.prompt = self.window.prompt.take();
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
        0 | 1 | 2 | 4 | 5 if !body.is_null() && (1..=4096).contains(&len) => unsafe {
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
    fn only_distinct_static_dialog_bodies_reach_language_detection() {
        let mut q = Queue::default();
        let body = b"Choose a destination from the following list";
        q.list(1, 0, body, Instant::now());
        assert!(q.samples.pending.is_empty());
        q.flags = crate::preferences::LEARNING;
        for style in [0, 1, 2, 4, 5] {
            let text = [body.as_slice(), &[b'0' + style]].concat();
            q.list(1, style.into(), &text, Instant::now());
            assert!(q.samples.pending.pop_front().is_some());
            q.list(1, style.into(), &text, Instant::now());
            assert!(q.samples.pending.is_empty());
            q.list(1, 3, b"", Instant::now());
            assert!(q.samples.pending.is_empty());
            assert!(q.pending.is_empty());
        }
    }

    #[test]
    fn reply_prompt_never_carries_over_into_a_password_window() {
        let mut q = Queue::default();
        q.list(1, 1, b"Choose a destination", Instant::now());
        assert_eq!(
            q.window.prompt(Page::Utf8).as_deref(),
            Some("Choose a destination")
        );
        q.list(2, 3, b"", Instant::now());
        assert!(q.window.prompt(Page::Utf8).is_none());
    }

    #[test]
    fn dialog_llm_collects_one_window_and_waits_for_a_rejected_row() {
        use crate::contract::{Batch, BatchResult, Reply};
        let _lock = super::super::tests::FIXTURE.lock().unwrap();
        configure(2, Page::Utf8 as u32);
        let (mut svc, requests, replies) = crate::service::tests::ready_llm(2);
        let run = |svc: &mut Service| {
            tick(Page::Utf8, 1, Some(svc), Path::new(""), &mut None, &mut Default::default());
        };
        let title = b"Ficha";
        let button = b"Cerrar";
        let raw = format!("Descripción\n{}\n{{FFFFFF}}Estado: {{00FF00}}Normal\nAdvertencia",
                          "Una persona con una chaqueta y pantalones de color oscuro. ".repeat(10));
        let body = raw.as_bytes();
        dialog_drawing(true);
        {
            let mut q = QUEUE.lock().unwrap();
            q.list(12, 0, &[], Instant::now());
            for (text, control) in [(body, 0x102), (button.as_slice(), 0x302), (title.as_slice(), 0x202)] {
                q.note_control(text, control);
                q.presentation(Surface::Dialog, text, 0);
            }
        }
        run(&mut svc);
        dialog_drawing(false);
        assert!(svc.poll() && requests.try_recv().is_err());
        run(&mut svc);
        assert!(svc.poll());
        let next = || serde_json::from_str::<Batch>(&requests.try_recv().unwrap().0).unwrap();
        let first = next();
        assert_eq!(first.items.len(), 6);
        assert!(requests.try_recv().is_err());
        assert_eq!(first.fields[0].unwrap().role, Role::Title);
        assert_eq!(first.fields[1].unwrap().role, Role::Button);
        assert_eq!(first.fields[4].unwrap().row, 2);
        assert_eq!(first.items[4], "\x1eEstado: \x1fNormal");
        let send = |id, values: &[&str]| {
            let replies_for_batch = values.iter().map(|text| Reply {
                status: if text.is_empty() { 12 } else { 2 }, text: text.to_string(), ..Default::default()
            }).collect();
            replies.send(serde_json::to_string(&BatchResult { fields: None, commands: vec![], id, replies: replies_for_batch }).unwrap()).unwrap();
        };
        send(first.id, &["Карточка", "Закрыть", "Описание", "Человек в тёмной одежде.",
                         "0:Состояние: \x1f1:Норма", ""]);
        assert!(svc.poll());
        run(&mut svc);
        let retry = next();
        assert_eq!(retry.items, ["Advertencia"]);
        assert!(QUEUE.lock().unwrap().result(Surface::Dialog, title).is_none());
        send(retry.id, &[""]);
        assert!(svc.poll());
        run(&mut svc);
        let mut q = QUEUE.lock().unwrap();
        assert_eq!(q.presentation(Surface::Dialog, button, 0).as_deref(), Some("Закрыть"));
        assert_eq!(q.presentation(Surface::Dialog, title, 0).as_deref(), Some("Карточка"));
        let text = q.presentation(Surface::Dialog, body, 0).unwrap();
        assert!(text.contains("Описание\nЧеловек в тёмной одежде."));
        assert!(text.ends_with("{FFFFFF}Состояние: {00FF00}Норма\nAdvertencia"));
        drop(q);
        configure(0, 0);
    }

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
