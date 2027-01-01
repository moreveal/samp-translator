//! One text replacement path for verified native GTA display fields.
//! Draw callbacks own geometry and native pointers. Only owned bytes cross threads.
use crate::{
    language::{Route, Router},
    pipeline::{Output, render},
    service::Service,
    surfaces::{display_epoch, dynamic::{Capture, Warm}},
    view::MODES,
};
use samp_text::{
    Page,
    glyphs::{BasePaint, FontSession, SAN_LTD, Surface, encode_native, is_paint_code},
    presentation::{Display, Field, Snapshot},
};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

struct Source {
    field: Field,
    surface: Surface,
    raw: Box<[u8]>,
    until: Option<Instant>,
    base: Option<BasePaint>,
}

// Only an initially unpainted phrase can need to return to the native
// font color after alignment. Sample it on the owning draw, never later
// on a worker. Missing palette access does not gate ordinary translation.
fn inherited_paint(surface: Surface, raw: &[u8]) -> Option<BasePaint> {
    if surface == Surface::Menu || !raw.contains(&b'~') {
        return None;
    }
    if raw.get(..3).is_some_and(is_paint_code) || !raw.windows(3).any(is_paint_code) {
        return None;
    }
    static AVAILABLE: LazyLock<bool> = LazyLock::new(|| {
        // CFont::SetColor writes RGB and the token parser uses the
        // CHudColours table with a four-byte stride and inherited alpha.
        use crate::compat::{calls, matches};
        matches(0x719442, &[0xa2, 0x60, 0x1a, 0xc7, 0, 0x88, 0x25, 0x61, 0x1a, 0xc7, 0])
            && matches(0x719452, &[0x88, 0x0d, 0x62, 0x1a, 0xc7, 0])
            && matches(0x718f41, &[0xb9, 0x2c, 0xb2, 0xba, 0])
            && calls(0x718f46, 0x58fee0)
            && matches(0x58fee5, &[0x8d, 0x04, 0x81])
    });
    if !*AVAILABLE { return None; }
    BasePaint::from_rgb(crate::client::copy(0xc71a60)?, &crate::client::copy(0xbab22c)?)
}

// Keep a verified reading per native field. A different font, word, key,
// control, or contextual number requires a new worker-side observation.
struct Replay {
    request: samp_text::presentation::Request,
    page: Page,
    input: Option<samp_text::glyphs::Profile>,
    output: Option<samp_text::glyphs::Profile>,
    answers: Warm,
}

impl Replay {
    fn present(&self, source: &Source, now: Instant) -> Option<Vec<u8>> {
        let mut display = Display::default();
        if self.request.document().base_paint() != source.base { return None; }
        let request = display.replace_screen(Snapshot {
            field: source.field, surface: source.surface, raw: &source.raw,
            page: self.page, profile: self.input, until: source.until,
        }, None, source.base).ok()??;
        let doc = request.document();
        let shape = |(kind, value)| (kind, if kind == samp_text::Kind::Number { "" } else { value });
        if !doc.spans().map(shape).eq(self.request.document().spans().map(shape)) {
            return None;
        }
        let text = render(doc, &mut &self.answers, 16, false).tagged(0xffffff)?;
        if !display.complete(&request, text, now) { return None; }
        screen_bytes(source.field, doc, display.replacement(source.field, now, |_| true)?, self.output)
    }
}

struct Live {
    replay: Option<Box<Replay>>,
    frame: u32,
    seen: Instant,
    source: Arc<Source>,
    result: Option<Vec<u8>>,
    retry: Option<Instant>,
}

#[derive(Default)]
struct Draws {
    epoch: u32,
    enabled: bool,
    fields: HashMap<Field, Live>,
    waiting: VecDeque<Arc<Source>>,
}

static DRAWS: LazyLock<Mutex<Draws>> = LazyLock::new(Default::default);
const LABEL_LIMIT: usize = 128;
const LIMIT: usize = 2304 + 27 + 7 + LABEL_LIMIT;
const FRESH: Duration = Duration::from_millis(750);

impl Draws {
    fn observe(
        &mut self,
        field: Field,
        surface: Surface,
        raw: &[u8],
        frame: u32,
        now: Instant,
        until: Option<Instant>,
    ) -> Option<&[u8]> {
        let base = inherited_paint(surface, raw);
        let fresh = self.fields.get(&field).is_some_and(|v| {
            (frame == v.frame
                || (matches!(surface, Surface::TextDraw { .. })
                    && frame.wrapping_sub(v.frame) == 1))
                && now.saturating_duration_since(v.seen) < FRESH
                && v.source.until.is_none_or(|end| now < end)
                && v.source.surface == surface
                && v.source.base == base
                && v.source.raw.as_ref() == raw
        });
        if fresh {
            let item = self.fields.get_mut(&field)?;
            item.frame = frame;
            item.seen = now;
            if item.retry.is_some_and(|deadline| now >= deadline) {
                item.retry = None;
                self.waiting.push_back(item.source.clone());
            }
            return item.result.as_deref();
        }
        let previous = self.fields.remove(&field);
        if previous.is_some() {
            self.waiting.retain(|v| v.field != field);
        }
        if matches!(field, Field::MenuLabel(_)) && previous.is_none()
            && self.fields.keys().filter(|f| matches!(f, Field::MenuLabel(_))).count() >= LABEL_LIMIT
        {
            let (&stale, _) = self.fields.iter()
                .filter(|(f, live)| matches!(f, Field::MenuLabel(_)) && now.saturating_duration_since(live.seen) >= FRESH)
                .min_by_key(|(_, live)| live.seen)?;
            self.fields.remove(&stale);
            self.waiting.retain(|v| v.field != stale);
        }
        if raw.is_empty()
            || self.fields.len() >= LIMIT
            || (surface == Surface::GameText && until.is_none_or(|end| now >= end))
        {
            return None;
        }
        let source = Arc::new(Source {
            field,
            surface,
            raw: raw.into(),
            until,
            base,
        });
        if let Some(replay) = previous.filter(|live| live.source.surface == surface)
            .and_then(|live| live.replay)
            && let Some(bytes) = replay.present(&source, now)
        {
            let item = self.fields.entry(field).or_insert(Live {
                replay: Some(replay), frame, seen: now, source,
                result: Some(bytes), retry: None,
            });
            return item.result.as_deref();
        }
        // Preserve the request currently running, then serve timed HUD messages
        // ahead of additional persistent fields.
        if surface == Surface::GameText && !self.waiting.is_empty() {
            let at = 1 + self
                .waiting
                .iter()
                .skip(1)
                .take_while(|v| v.surface == Surface::GameText)
                .count();
            self.waiting.insert(at, source.clone());
        } else {
            self.waiting.push_back(source.clone());
        }
        self.fields.insert(
            field,
            Live {
                replay: None,
                frame,
                seen: now,
                source,
                result: None,
                retry: None,
            },
        );
        None
    }

    fn redecode(&mut self) {
        self.waiting.clear();
        for live in self.fields.values_mut() {
            live.replay = None;
            live.result = None;
            live.retry = None;
            self.waiting.push_back(live.source.clone());
        }
        self.waiting.make_contiguous().sort_by_key(|s| (s.until.is_none(), s.until));
    }

    fn next(&mut self, now: Instant) -> Option<Arc<Source>> {
        while let Some(ticket) = self.waiting.front() {
            if self.fields.get(&ticket.field).is_some_and(|live| {
                Arc::ptr_eq(&live.source, ticket)
                    && ticket.until.is_none_or(|end| now < end)
                    && now.saturating_duration_since(live.seen) < FRESH
            }) {
                return Some(ticket.clone());
            }
            self.waiting.pop_front();
        }
        None
    }

    fn retry_after(&mut self, source: &Arc<Source>, deadline: Instant) {
        self.finish(source, None);
        if let Some(live) = self.fields.get_mut(&source.field)
            && Arc::ptr_eq(&live.source, source)
            && source.until.is_none_or(|end| deadline < end)
        {
            live.retry = Some(deadline);
        }
    }

    fn finish(&mut self, source: &Arc<Source>, result: Option<Vec<u8>>) {
        if self
            .waiting
            .front()
            .is_some_and(|first| Arc::ptr_eq(first, source))
        {
            self.waiting.pop_front();
            if let Some(live) = self.fields.get_mut(&source.field)
                && Arc::ptr_eq(&live.source, source)
            {
                live.result = result;
            }
        }
    }
}

pub fn configure(enabled: bool) {
    if let Ok(mut draws) = DRAWS.lock() {
        let epoch = display_epoch();
        if draws.epoch != epoch || draws.enabled != enabled {
            *draws = Draws {
                epoch,
                enabled,
                ..Default::default()
            };
        }
    }
}

fn field(id: u32) -> Option<Field> {
    match id {
        0..=2047 => Some(Field::Global(id as u16)),
        2048..=2303 => Some(Field::Personal((id - 2048) as u16)),
        _ => None,
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn st_gta_cell(
    id: u32,
    frame: u32,
    font: u32,
    raw: *const u8,
    len: u32,
    out: *mut u8,
) -> bool {
    let Some(field) = field(id) else { return false };
    if font > 3 || raw.is_null() || out.is_null() || !(1..=800).contains(&len) {
        return false;
    }
    let bytes = unsafe { std::slice::from_raw_parts(raw, len as usize) };
    let buffer = unsafe { std::slice::from_raw_parts_mut(out, 801) };
    replacement(
        field,
        Surface::TextDraw { font: font as u8 },
        frame,
        bytes,
        None,
        buffer,
    )
}

// Only the visible UTF-8 span enters the existing screen-text queue.
// Static labels use a module offset. Dynamic fields use a bounded cache
// keyed by the content, never by a pointer into host storage.
#[unsafe(no_mangle)]
unsafe extern "C" fn room_control_label(
    mut offset: u32, text: *const u8, len: u32, translated: *mut u8,
) -> u32 {
    if text.is_null() || translated.is_null() || !(1..=256).contains(&len) {
        return 0;
    }
    let raw = unsafe { std::slice::from_raw_parts(text, len as usize) };
    let Ok(value) = std::str::from_utf8(raw) else { return 0 };
    if value.contains(['#', '~']) || (offset != 0 && value.contains('%')) || value.chars().any(char::is_control)
        || !value.chars().any(char::is_alphabetic)
    {
        return 0;
    }
    if offset == 0 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut key = DefaultHasher::new();
        raw.hash(&mut key);
        offset = (key.finish() as u32) | 0x8000_0000;
    }
    crate::native::DisplayEvent::RoomControlObserved.record();
    let epoch = display_epoch();
    let out = unsafe { std::slice::from_raw_parts_mut(translated, 801) };
    if !replacement(Field::MenuLabel(offset), Surface::Menu, 0, raw, None, out) {
        return 0;
    }
    epoch
}

#[unsafe(no_mangle)]
extern "C" fn room_control_current(epoch: u32) -> bool {
    epoch == display_epoch() && DRAWS.try_lock().is_ok_and(|q| q.enabled && q.epoch == epoch)
}

fn screen_bytes(field: Field, doc: &samp_text::Document, value: &str,
                output: Option<samp_text::glyphs::Profile>) -> Option<Vec<u8>> {
    if matches!(field, Field::MenuLabel(_)) {
        return (value.len() <= 800 && !value.contains("##") && !value.chars().any(char::is_control))
            .then(|| value.as_bytes().to_vec());
    }
    encode_native(doc, value, output, 800).ok()
}

// All adapters keep their own native storage. A failed lookup never changes it.
pub(crate) fn replacement(
    field: Field,
    surface: Surface,
    revision: u32,
    bytes: &[u8],
    until: Option<Instant>,
    out: &mut [u8],
) -> bool {
    let page = matches!(field, Field::MenuLabel(_)).then_some(Page::Utf8);
    crate::dictionary::observe(16, bytes, page);
    let Ok(mut draws) = DRAWS.try_lock() else {
        return false;
    };
    if !draws.enabled || draws.epoch != display_epoch() {
        return false;
    }
    let Some(value) = draws.observe(field, surface, bytes, revision, Instant::now(), until) else {
        return false;
    };
    if value.is_empty() || value.len() >= out.len() || value == bytes {
        return false;
    }
    out[..value.len()].copy_from_slice(value);
    out[value.len()] = 0;
    true
}

#[derive(Default)]
pub struct Worker {
    fonts: FontSession,
    active: Option<(Arc<Source>, samp_text::presentation::Request, Option<samp_text::Document>)>,
    display: Display,
}

impl Worker {
    // Translation settings and backend changes do not change the server font.
    pub fn reset_translation(&mut self) {
        self.active = None;
        self.display.clear();
    }

    pub fn tick(
        &mut self,
        page: Page,
        mode: usize,
        root: &Path,
        router: &mut Router,
        service: &mut Service,
    ) {
        let count = DRAWS.try_lock().map_or(0, |q| q.waiting.len());
        let start = Instant::now();
        for _ in 0..count {
            self.visit(page, mode, root, router, service);
            // Share the existing background admission time budget with labels.
            if start.elapsed() >= Duration::from_micros(250) { break; }
        }
    }

    fn visit(
        &mut self,
        page: Page,
        mode: usize,
        root: &Path,
        router: &mut Router,
        service: &mut Service,
    ) {
        if !service.ready {
            return;
        }
        let Some(source) = DRAWS.lock().ok().and_then(|mut q| {
            if q.enabled && q.epoch == display_epoch() {
                q.next(Instant::now())
            } else {
                None
            }
        }) else {
            self.active = None;
            self.display.clear();
            return;
        };
        let finish = |result| {
            if let Ok(mut draws) = DRAWS.lock() {
                draws.finish(&source, result);
            }
        };
        let label = matches!(source.field, Field::MenuLabel(_));
        let page = if label { Page::Utf8 } else { page };
        if !self
            .active
            .as_ref()
            .is_some_and(|(key, ..)| Arc::ptr_eq(key, &source))
        {
            self.active = None;
            self.display.clear();
            let russian = MODES[mode].0.starts_with("ru-");
            let input = Snapshot {
                field: source.field,
                surface: source.surface,
                raw: &source.raw,
                profile: None,
                page,
                until: source.until,
            };
            let before = self.fonts.state();
            let request = self.display.replace_screen(
                input, (russian && !label).then_some(&mut self.fonts), source.base,
            );
            if before != self.fonts.state() {
                // Retry from original bytes, including previously skipped fields.
                if let Ok(mut draws) = DRAWS.lock() {
                    draws.redecode();
                }
                return;
            }
            let Ok(Some(request)) = request else {
                return finish(None);
            };
            let view = crate::surfaces::incoming_view(request.document());
            if view.is_none() && russian && request.document().text().is_ascii() {
                return finish(None);
            }
            self.active = Some((source.clone(), request, view));
        }
        let Some((_, request, view)) = &self.active else {
            return;
        };
        let doc = view.as_ref().unwrap_or_else(|| request.document());
        let mut answers = None;
        let result = match router.route_for(root, mode, doc, service) {
            Route::Translate(worker) if view.is_none()
                && doc.spans().any(|(kind, _)| kind == samp_text::Kind::Number) => {
                let mut capture = Capture::new(worker);
                let result = render(doc, &mut capture, 16, false);
                if matches!(result, Output::Final(_)) { answers = Some(capture.freeze()); }
                result
            }
            Route::Translate(worker) => render(doc, worker, 16, false),
            Route::Original => return finish(None),
            Route::RetryAt(deadline) => {
                if let Ok(mut draws) = DRAWS.lock() {
                    draws.retry_after(&source, deadline);
                }
                return;
            }
        };
        if matches!(result, Output::Pending | Output::Preview(_)) {
            if let Ok(mut draws) = DRAWS.lock()
                && draws.waiting.len() > 1
                && draws.waiting.front().is_some_and(|head| Arc::ptr_eq(head, &source))
            {
                draws.waiting.rotate_left(1);
            }
            return;
        }
        let Some(text) = result.tagged(0xffffff) else {
            return finish(None);
        };
        let now = Instant::now();
        if !self.display.complete(request, text, now) {
            return finish(None);
        }
        // The native GTA font uses display slots independently of the
        // server page and of any input profile learned for that connection.
        let output = MODES[mode].0.ends_with("-ru").then_some(SAN_LTD);
        let bytes = self
            .display
            .replacement(source.field, now, |_| true)
            .and_then(|s| screen_bytes(source.field, request.document(), s, output));
        if let Ok(mut draws) = DRAWS.lock() {
            draws.finish(&source, bytes);
            if let Some(answers) = answers
                && let Some(live) = draws.fields.get_mut(&source.field)
                && Arc::ptr_eq(&live.source, &source) && live.result.is_some()
            {
                live.replay = Some(Box::new(Replay {
                    request: request.clone(), page, output, answers,
                    input: MODES[mode].0.starts_with("ru-").then(|| self.fonts.fallback()),
                }));
            }
        }
        self.active = None;
    }
}

use minhook::MinHook;
use std::ffi::c_void;
unsafe extern "C" {
    fn st_gta_pool() -> *mut c_void;
    fn st_gta_print() -> *mut c_void;
    static mut gta_expand: *mut c_void;
    static mut gta_pool_original: *mut c_void;
    static mut gta_print_original: *mut c_void;
    #[cfg(test)]
    fn st_check_gta_owner() -> bool;
}

use crate::compat::{calls, matches};

// SetText bounds the original to 800 bytes and terminates it before the
// scratch area. It treats style 4 and a nonnegative texture index separately.
// The constructor supplies independent evidence for both packed fields and
// calls the same setter. Its position differs between the client profiles.
fn text_storage(draw: usize) -> bool {
    let set = draw - 0x520;
    matches(set + 0x29, &[0x3d, 0x20, 3, 0, 0])
        && matches(set + 0x41, &[0xc6, 0x85, 0x20, 3, 0, 0, 0])
        && matches(
            set + 0xf5,
            &[
                0x83, 0xbd, 0x87, 9, 0, 0, 4, 0x75, 0x26, 0x8b, 0x85, 0xa3, 9, 0, 0, 0x83, 0xf8,
                0xff,
            ],
        )
        && [draw + 0x180, draw + 0x260].into_iter().any(|ctor| {
            matches(
                ctor + 0xb4,
                &[0x0f, 0xb6, 0x48, 0x1f, 0x89, 0x8e, 0x87, 9, 0, 0],
            ) && matches(ctor + 0x138, &[0x89, 0xbe, 0xa3, 9, 0, 0, 0x8b, 0xce])
                && calls(ctor + 0x140, set)
                && matches(ctor + 0x145, &[0x83, 0xbe, 0x87, 9, 0, 0, 4])
        })
}

// A jump can hide a non-hooked instruction. Never inspect or call its
// destination. An intact instruction with a conflicting operand is a hard
// mismatch, even when the constructor is still compatible.
fn obscured(at: usize) -> bool {
    matches(at, &[0xe9]) || matches(at, &[0xff, 0x25])
}

// Both actual callback sites must remain intact. Draw-time ownership also
// requires exact pointer equality with an occupied slot's scratch buffer.
fn layout(base: usize, p: crate::profiles::Screen) -> Result<bool, &'static str> {
    if p.pool == 0 || p.draw < 0x2e0 || p.print == 0 {
        return Err("TextDraw unavailable: missing or ambiguous draw path\n");
    }
    let (pool, draw, print) = (base + p.pool, base + p.draw, base + p.print);
    if !matches(pool, &[0xa1])
        || !matches(
            pool + 0x14,
            &[
                0x83, 0x3c, 0xb7, 0, 0x74, 0x0c, 0x8b, 0x8c, 0xb7, 0, 0x24, 0, 0,
            ],
        )
        || !calls(pool + 0x21, draw)
        || !matches(pool + 0x26, &[0x46, 0x81, 0xfe, 0, 9, 0, 0, 0x75, 0xe5])
    {
        return Err("TextDraw unavailable: pool layout mismatch\n");
    }
    let mut alternate = false;
    for (at, expected, reason) in [
        (
            draw,
            &[0x83, 0xb9, 0xa3, 9, 0, 0, 0xff][..],
            "TextDraw unavailable: texture selector mismatch\n",
        ),
        (
            draw - 0x2b7,
            &[0x8d, 0xbe, 0x21, 3, 0, 0],
            "TextDraw unavailable: scratch pointer mismatch\n",
        ),
        (
            draw - 0x156,
            &[0x8b, 0x96, 0x87, 9, 0, 0],
            "TextDraw unavailable: style field mismatch\n",
        ),
    ] {
        if !matches(at, expected) {
            if !obscured(at) {
                return Err(reason);
            }
            alternate = true;
        }
    }
    if alternate {
        if !text_storage(draw) {
            return Err("TextDraw unavailable: text storage not verified\n");
        }
        // Confirm the local text branch, its object register and the byte
        // copy into +801. A detached branch or a different stride is unsafe.
        if !matches(draw + 14, &[0xe9, 0x0d, 0xfd, 0xff, 0xff])
            || !matches(draw - 0x2e0, &[0x83, 0xec, 0x18, 0x56, 0x8b, 0xf1])
            || !matches(
                draw - 0x2b0,
                &[
                    0x8a, 8, 0x88, 0x88, 0x21, 3, 0, 0, 0x40, 0x84, 0xc9, 0x75, 0xf3,
                ],
            )
        {
            return Err("TextDraw unavailable: text branch not verified\n");
        }
    }
    if !calls(draw - 0xd7, print)
        || !matches(
            print,
            &[
                0x55, 0x8b, 0xec, 0xff, 0x75, 0x10, 0xff, 0x75, 0x0c, 0xff, 0x75, 8,
            ],
        )
        || !matches(print + 17, &[0xff, 0xd0, 0x58, 0x58, 0x58, 0x5d, 0xc3])
    {
        return Err("TextDraw unavailable: font bridge mismatch\n");
    }
    Ok(alternate)
}

fn key_bridge(base: usize, p: crate::profiles::Screen) -> bool {
    matches(base + p.draw - 0x134, &[0x8a, 0x86, 0xc0, 9, 0, 0])
        && calls(base + p.draw - 0x126, base + p.print + 0x110)
        && matches(
            base + p.print + 0x110,
            &[0xb8, 0x60, 0xe1, 0x69, 0, 0xff, 0xe0],
        )
}
fn key_resolver(base: usize, p: crate::profiles::Screen) -> *mut c_void {
    if key_bridge(base, p) && crate::client::copy::<4>(0x69e160) == Some([0x8b, 0x54, 0x24, 4]) {
        (base + p.print + 0x110) as *mut c_void
    } else {
        std::ptr::null_mut()
    }
}

pub unsafe fn install(base: usize, p: crate::profiles::Screen) -> &'static str {
    let alternate = match layout(base, p) {
        Ok(value) => value,
        Err(reason) => return reason,
    };
    let pool = (base + p.pool) as *mut c_void;
    let print = (base + p.print) as *mut c_void;
    unsafe {
        let Ok(draw) = MinHook::create_hook(pool, st_gta_pool()) else {
            return "TextDraw unavailable: pool already owned\n";
        };
        let Ok(font) = MinHook::create_hook(print, st_gta_print()) else {
            let _ = MinHook::remove_hook(pool);
            return "TextDraw unavailable: font bridge already owned\n";
        };
        gta_expand = key_resolver(base, p);
        gta_pool_original = draw;
        gta_print_original = font;
        if MinHook::enable_hook(print).is_err() || MinHook::enable_hook(pool).is_err() {
            let _ = MinHook::remove_hook(pool);
            let _ = MinHook::remove_hook(print);
            return "TextDraw unavailable: activation failed\n";
        }
    }
    crate::native::screen_text_available();
    if alternate && unsafe { gta_expand.is_null() } {
        "TextDraw: active via text storage, control key ABI unavailable\n"
    } else if alternate {
        "TextDraw: active via text storage with bindings\n"
    } else if unsafe { gta_expand.is_null() } {
        "TextDraw: active, control key ABI unavailable\n"
    } else {
        "TextDraw: scoped font bridge active with bindings\n"
    }
}

#[cfg(test)]
pub fn check_textdraw_layout(base: usize, p: crate::profiles::Screen) {
    use crate::client::copy;
    assert_eq!(layout(base, p), Ok(false));
    assert!(key_bridge(base, p));
    // Only mutate a non-executable copy. Keep the original RVA differences
    // between the pool, setter, text branch and font bridge.
    let mut image = vec![0u8; p.draw + 0x420];
    image[p.pool..p.pool + 0x40].copy_from_slice(&copy::<0x40>(base + p.pool).unwrap());
    image[p.print..p.print + 0x120].copy_from_slice(&copy::<0x120>(base + p.print).unwrap());
    image[p.draw - 0x520..].copy_from_slice(&copy::<0x940>(base + p.draw - 0x520).unwrap());
    let addr = image.as_ptr() as usize;
    assert_eq!(layout(addr, p), Ok(false));
    let draw = p.draw;
    let ctor = [draw + 0x180, draw + 0x260]
        .into_iter()
        .find(|&at| calls(addr + at + 0x140, addr + draw - 0x520))
        .unwrap();
    // Incompatible operands never become evidence of an external callback.
    for bad in [draw + 2, draw - 0x2b5, draw - 0x154] {
        image[bad] ^= 1;
        assert!(layout(addr, p).is_err());
        image[bad] ^= 1;
    }
    for site in [draw, draw - 0x2b7, draw - 0x156] {
        let saved = image[site..site + 5].to_vec();
        image[site..site + 5].copy_from_slice(&[0xe9, 0, 0, 0, 0]);
        assert_eq!(layout(addr, p), Ok(true));
        for bad in [
            p.pool,
            p.pool + 0x1e,
            p.pool + 0x22,
            draw - 0x4df,
            draw - 0x42b,
            draw - 0x422,
            ctor + 0xb4,
            ctor + 0x138,
            ctor + 0x141,
            draw + 14,
            draw - 0x2ac,
            draw - 0xd6,
            p.print,
            p.print + 17,
        ] {
            image[bad] ^= 1;
            assert!(
                layout(addr, p).is_err(),
                "accepted invalid TextDraw field at {bad:x}"
            );
            image[bad] ^= 1;
        }
        image[site..site + 2].copy_from_slice(&[0xff, 0x25]);
        assert_eq!(layout(addr, p), Ok(true));
        image[site..site + 5].copy_from_slice(&saved);
    }
    for bad in [draw - 0x134, draw - 0x125, p.print + 0x110] {
        image[bad] ^= 1;
        assert!(!key_bridge(addr, p));
        assert_eq!(layout(addr, p), Ok(false));
        image[bad] ^= 1;
    }
}

#[cfg(test)]
pub fn check_layout(base: usize, p: crate::profiles::Screen) {
    check_textdraw_layout(base, p);
    unsafe {
        assert!(st_check_gta_owner());
        let pool = (base + p.pool) as *mut c_void;
        let print = (base + p.print) as *mut c_void;
        MinHook::create_hook(print, st_gta_print()).unwrap();
        assert!(install(base, p).contains("already owned"));
        MinHook::remove_hook(print).unwrap();
        assert!(install(base, p).contains("active"));
        MinHook::remove_hook(pool).unwrap();
        MinHook::remove_hook(print).unwrap();
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod screen_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_control_labels_share_the_menu_queue_and_keep_unicode() {
        let field = Field::MenuLabel(38);
        let mut draws = Draws::default();
        let now = Instant::now();
        let raw = "Размер шрифта".as_bytes();
        let mut display = Display::default();
        let input = Snapshot { field, surface: Surface::Menu, raw, page: Page::Utf8, profile: None, until: None };
        let request = display.replace(input, |_| panic!()).unwrap().unwrap();
        assert_eq!(request.document().text(), "Размер шрифта");
        let text = "Veličina slova";
        assert!(display.complete(&request, text.to_owned(), now));
        let output = screen_bytes(field, request.document(), text, None).unwrap();
        assert_eq!(output, text.as_bytes());
        assert!(screen_bytes(field, request.document(), "x##id", None).is_none());
        assert!(draws.observe(field, Surface::Menu, raw, 0, now, None).is_none());
        let ticket = draws.next(now).unwrap();
        draws.finish(&ticket, Some(output));
        assert_eq!(draws.observe(field, Surface::Menu, raw, 0, now, None), Some(text.as_bytes()));
        assert!(draws.observe(Field::MenuTitle, Surface::Menu, raw, 0, now, None).is_none());
    }

    #[test]
    fn room_status_icons_survive_screen_translation() {
        let raw = "\u{f0c9} Ожидание 45 секунд".as_bytes();
        let field = Field::MenuLabel(88);
        let mut display = Display::default();
        let input = Snapshot { field, surface: Surface::Menu, raw, page: Page::Cp1251, profile: None, until: None };
        let request = display.replace(input, |_| panic!()).unwrap().unwrap();
        assert_eq!(request.document().spans().next(), Some((samp_text::Kind::Literal, "\u{f0c9}")));
        let now = Instant::now();
        assert!(!display.complete(&request, "Wait 45 seconds".into(), now));
        assert!(display.complete(&request, "\u{f0c9} Wait 45 seconds".into(), now));
    }

    #[test]
    fn screen_counter_reuses_llm_phrase_with_native_sanltd_bytes() {
        use crate::pipeline::{Alignment, Answer, Engine};
        struct Model;
        impl Engine for Model {
            fn alignment(&self) -> Alignment { Alignment::Llm }
            fn query(&mut self, key: &str, _: bool) -> Answer<'_> {
                assert_eq!(key, "Hospital");
                Answer::Final("Больница")
            }
        }
        let now = Instant::now();
        let field = Field::GameText(4);
        let surface = Surface::GameText;
        let until = Some(now + Duration::from_secs(5));
        let raw = b"~w~Hospital ~y~110/300";
        let mut display = Display::default();
        let request = display.replace(Snapshot {
            field, surface, raw, page: Page::Cp1252, profile: None, until,
        }, |c| c.russian_reading()).unwrap().unwrap();
        let mut model = Model;
        let mut capture = Capture::new(&mut model);
        let doc = request.document();
        let text = render(doc, &mut capture, 16, false).tagged(0).unwrap();
        assert_eq!(text, "~w~Больница ~y~110/300");
        let bytes = screen_bytes(field, doc, &text, Some(SAN_LTD)).unwrap();
        assert_eq!(bytes, encode_native(doc, "~w~Больница ~y~110/300", Some(SAN_LTD), 800).unwrap());
        let replay = Replay {
            request, page: Page::Cp1252, input: None, output: Some(SAN_LTD), answers: capture.freeze(),
        };
        let next = Source { field, surface, raw: b"~w~Hospital ~y~111/300".as_slice().into(), until, base: None };
        let updated = replay.present(&next, now).unwrap();
        assert_eq!(&bytes[..bytes.len()-7], &updated[..updated.len()-7]);
        assert!(updated.ends_with(b"111/300"));
    }

    #[test]
    fn document_textdraw_replays_values_with_native_controls() {
        use crate::pipeline::{Answer, Engine};
        struct Offline;
        impl Engine for Offline {
            fn query(&mut self, key: &str, _: bool) -> Answer<'_> {
                match key {
                    "Entrega" => Answer::Final("Delivery"),
                    "Distancia:" => Answer::Final("Distance:"),
                    "metros" => Answer::Final("meters"),
                    _ => panic!("unexpected field"),
                }
            }
        }
        let mut draws = Draws::default();
        let now = Instant::now();
        let field = Field::Global(2);
        let surface = Surface::TextDraw { font: 1 };
        let raw = b"~g~Entrega~n~Distancia: 898 metros";
        draws.observe(field, surface, raw, 1, now, None);
        let mut display = Display::default();
        let request = display.replace(Snapshot {
            field, surface, raw, page: Page::Utf8, profile: None, until: None,
        }, |c| c.russian_reading()).unwrap().unwrap();
        let mut engine = Offline;
        let mut capture = Capture::new(&mut engine);
        let translated = render(request.document(), &mut capture, 16, false).tagged(0).unwrap();
        let first = draws.next(now).unwrap();
        draws.finish(&first, Some(translated.into_bytes()));
        draws.fields.get_mut(&field).unwrap().replay = Some(Box::new(Replay {
            request, page: Page::Utf8, input: None, output: None, answers: capture.freeze(),
        }));
        let shown = draws.observe(field, surface, b"~g~Entrega~n~Distancia: 569 metros", 3, now, None);
        assert_eq!(shown, Some(b"~g~Delivery~n~Distance: 569 meters".as_slice()));
        assert!(draws.waiting.is_empty());
        assert!(draws.observe(field, surface, b"~r~Entrega~n~Distancia: 123 metros", 4, now, None).is_none());
        assert_eq!(draws.waiting.len(), 1);
    }

    #[test]
    fn font_change_replays_original_fields_without_extending_deadlines() {
        let mut draws = Draws::default();
        let now = Instant::now();
        let end = now + Duration::from_millis(100);
        let id = Field::Global(2);
        let surface = Surface::TextDraw { font: 1 };
        draws.observe(id, surface, b"6AHK", 1, now, None);
        let first = draws.next(now).unwrap();
        draws.finish(&first, Some(b"old".to_vec()));
        draws.observe(Field::GameText(1), Surface::GameText, b"hud", 1, now, Some(end));
        draws.redecode();
        assert_eq!(draws.next(now).unwrap().until, Some(end));
        assert!(draws.observe(id, surface, b"6AHK", 2, end, None).is_none());
        assert_eq!(draws.next(end).unwrap().raw.as_ref(), b"6AHK");
        assert_eq!(draws.waiting.len(), 1);
    }

    #[test]
    fn route_cooldown_does_not_block_other_fields_or_revive_expired_hud() {
        let mut draws = Draws::default();
        let now = Instant::now();
        let at = now + Duration::from_millis(100);
        let menu = Field::MenuTitle;
        let hud = Field::GameText(1);
        draws.observe(menu, Surface::Menu, b"title", 1, now, None);
        draws.observe(hud, Surface::GameText, b"timed", 3, now, Some(at));
        let title = draws.next(now).unwrap();
        draws.retry_after(&title, at);
        let timed = draws.next(now).unwrap();
        assert_eq!(timed.field, hud);
        draws.retry_after(&timed, at);
        draws.observe(menu, Surface::Menu, b"title", 1, now, None);
        assert!(draws.next(at).is_none());
        draws.observe(hud, Surface::GameText, b"timed", 3, at, Some(at));
        for _ in 0..2 {
            draws.observe(menu, Surface::Menu, b"title", 1, at, None);
        }
        assert_eq!(draws.waiting.len(), 1);
        assert!(Arc::ptr_eq(&draws.next(at).unwrap(), &title));
    }
    #[test]
    fn short_hud_messages_get_the_next_free_turn_and_reject_same_text_replays() {
        let mut draws = Draws::default();
        let now = Instant::now();
        for id in 0..3 {
            draws.observe(
                Field::Global(id),
                Surface::TextDraw { font: 1 },
                b"display",
                1,
                now,
                None,
            );
        }
        let hud = Field::GameText(4);
        let until = Some(now + Duration::from_millis(5));
        draws.observe(hud, Surface::GameText, b"timed", 1, now, until);
        let first = draws.next(now).unwrap();
        assert_eq!(first.field, Field::Global(0));
        draws.finish(&first, None);
        let timed = draws.next(now).unwrap();
        assert_eq!(timed.field, hud);
        draws.observe(hud, Surface::GameText, b"timed", 2, now, until);
        draws.finish(&timed, Some(b"stale".to_vec()));
        assert!(
            draws
                .observe(hud, Surface::GameText, b"timed", 2, now, until)
                .is_none()
        );
        let second = draws.next(now).unwrap();
        assert_eq!(second.field, Field::Global(1));
        draws.finish(&second, None);
        assert_eq!(draws.next(until.unwrap()).unwrap().field, Field::Global(2));
    }

    #[test]
    fn unrelated_or_reused_gta_fields_cannot_receive_old_work() {
        let mut draws = Draws::default();
        let now = Instant::now();
        let surface = Surface::TextDraw { font: 1 };
        let key = field(0).unwrap();
        assert_ne!(field(0), field(2048));
        assert_eq!(field(2304), None);
        draws.observe(key, surface, b"ABC", 1, now, None);
        let old = draws.next(now).unwrap();
        draws.observe(key, surface, b"ABC", 3, now, None);
        draws.finish(&old, Some(b"old".to_vec()));
        assert!(draws.observe(key, surface, b"ABC", 4, now, None).is_none());
        let current = draws.next(now).unwrap();
        draws.finish(&current, Some(b"new".to_vec()));
        assert_eq!(
            draws.observe(key, surface, b"ABC", 5, now, None),
            Some(b"new".as_slice())
        );
        assert!(draws.observe(key, surface, b"DEF", 5, now, None).is_none());
    }

    #[test]
    #[ignore = "requires installed offline ru-en, ko-en, en-ru and en-ko models"]
    fn native_textdraw_uses_sanltd_for_russian_and_rejects_unsupported_scripts() {
        let _model = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        for (pair, input, expected) in [
            ("ru-en", "Скидка", "Discount"),
            ("ko-en", "공항은 어디에 있나요?", "Where is the airport?"),
            ("en-ru", "Where is the airport?", "А где же аэропорт?"),
            ("en-ko", "Where is the airport?", "공항은 어디입니까?"),
        ] {
            configure(false);
            configure(true);
            let mut service = Service::installed(root.clone(), pair).unwrap();
            let mode = MODES.iter().position(|m| m.0 == pair).unwrap();
            let mut worker = Worker::default();
            let mut router = Router::default();
            let raw = format!("~g~{input}~w~");
            let translated = format!("~g~{expected}~w~");
            let start = Instant::now();
            let mut out = [0xa5; 801];
            let draw = |frame, buffer: &mut [u8; 801]| unsafe {
                st_gta_cell(0, frame, 1, raw.as_ptr(), raw.len() as u32, buffer.as_mut_ptr())
            };
            for frame in 1.. {
                assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
                assert!(!draw(frame, &mut out));
                assert_eq!(out, [0xa5; 801]);
                worker.tick(Page::Utf8, mode, &root, &mut router, &mut service);
                let Some(value) = worker.display.replacement(Field::Global(0), Instant::now(), |_| true)
                else {
                    std::thread::sleep(Duration::from_millis(2));
                    continue;
                };
                assert_eq!(value, translated);
                assert_eq!(service.revision, 1);
                // This is the actual byte-buffer handoff used by printGta.
                // A rejected replacement must leave every output byte alone.
                if pair == "en-ru" {
                    assert!(draw(frame, &mut out));
                    let slots = b"~g~A \x99\x9ae \x9be a\xaapo\xa3op\xa6?~w~\0";
                    assert_eq!(&out[..slots.len()], slots);
                } else if expected.is_ascii() {
                    assert!(draw(frame, &mut out));
                    assert_eq!(&out[..translated.len()], translated.as_bytes());
                    assert_eq!(out[translated.len()], 0);
                } else {
                    assert!(!draw(frame, &mut out));
                    assert_eq!(out, [0xa5; 801]);
                    assert!(DRAWS.lock().unwrap().waiting.is_empty());
                }
                assert_eq!(raw, format!("~g~{input}~w~"));
                break;
            }
        }
        configure(false);
    }

    #[test]
    #[ignore = "requires installed offline ru-en model"]
    fn room_labels_and_status_use_the_real_screen_worker() {
        let _model = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut service = Service::installed(root.clone(), "ru-en").unwrap();
        let mode = MODES.iter().position(|m| m.0 == "ru-en").unwrap();
        let mut worker = Worker::default();
        let mut router = Router::default();
        let start = Instant::now();
        let mut out = [0u8; 801];
        configure(true);
        for (id, text) in [
            (31, "Размер шрифта"),
            (0, "Общий"),
            (0, "Рабочий"),
            (0, "Объявления СМИ"),
            (0, "\u{f0c9} Задание: Поиграйте на гитаре 5 минут"),
        ] {
            let draw = |out: &mut [u8;801]| unsafe {
                room_control_label(id, text.as_ptr(), text.len() as u32, out.as_mut_ptr())
            };
            let epoch = loop {
                assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
                let epoch = draw(&mut out);
                if epoch != 0 { break epoch; }
                worker.tick(Page::Cp1251, mode, &root, &mut router, &mut service);
                std::thread::sleep(Duration::from_millis(2));
            };
            let result = std::str::from_utf8(out.split(|&v| v == 0).next().unwrap()).unwrap();
            assert!(result.chars().any(|c| c.is_ascii_alphabetic()), "{result}");
            if text.starts_with('\u{f0c9}') {
                assert!(result.starts_with('\u{f0c9}') && result.contains('5'), "{result}");
            }
            assert!(room_control_current(epoch));
            configure(false);
            assert!(!room_control_current(epoch));
            assert_eq!(draw(&mut out), 0);
            configure(true);
        }
        configure(false);
    }

    #[test]
    #[ignore = "requires installed offline ru-en model"]
    fn native_gta_pair_shares_real_worker_and_cancels_on_disconnect() {
        let _model = crate::service::MODEL_FIXTURE.lock().unwrap();
        let _queue = crate::surfaces::tests::FIXTURE.lock().unwrap();
        let root = std::path::PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut service = Service::installed(root.clone(), "ru-en").unwrap();
        let mode = MODES.iter().position(|m| m.0 == "ru-en").unwrap();
        let mut worker = Worker::default();
        let mut router = Router::default();
        configure(true);
        let plain = b"~r~\x8da\x9d~w~";
        let keyed = b"~r~\x8da\x9d~w~ ~k~~PED_SPRINT~";
        let expected = b"~r~tea~w~ ~k~~PED_SPRINT~";
        let mut out = [0u8; 801];
        let draw = |id, frame, out: &mut [u8; 801]| unsafe {
            let raw: &[u8] = if id == 0 { plain } else { keyed };
            st_gta_cell(
                id,
                frame,
                1,
                raw.as_ptr(),
                raw.len() as u32,
                out.as_mut_ptr(),
            )
        };
        let start = Instant::now();
        for frame in 1.. {
            assert!(service.poll() && start.elapsed() < Duration::from_secs(30));
            let a = draw(0, frame, &mut out);
            if a {
                assert!(out[..9].eq_ignore_ascii_case(b"~r~tea~w~"));
                assert_eq!(out[9], 0);
            }
            let b = draw(2048, frame, &mut out);
            let mut menu = [0; 32];
            let mut hud = [0; 128];
            let c = replacement(
                Field::MenuCell { row: 10, column: 1 },
                Surface::Menu,
                2,
                plain,
                None,
                &mut menu,
            );
            let deadline = Some(start + Duration::from_secs(30));
            let d = replacement(
                Field::GameText(3),
                Surface::GameText,
                1,
                keyed,
                deadline,
                &mut hud,
            );
            let mut green = [0; 128];
            let e = replacement(
                Field::GameText(4),
                Surface::GameText,
                1,
                b"~g~Ck\x9c\x9aka~w~",
                deadline,
                &mut green,
            );
            if a && b && c && d && e {
                assert!(green[..15].eq_ignore_ascii_case(b"~g~Discount~w~\0"));
                assert!(menu[..10].eq_ignore_ascii_case(b"~r~tea~w~\0"));
                assert_eq!(&hud[..=expected.len()], &out[..=expected.len()]);
                let mut short = [42; 9];
                assert!(!replacement(
                    Field::MenuCell { row: 10, column: 1 },
                    Surface::Menu,
                    2,
                    plain,
                    None,
                    &mut short
                ));
                assert_eq!(short, [42; 9]);
                assert!(!replacement(
                    Field::GameText(3),
                    Surface::GameText,
                    2,
                    keyed,
                    deadline,
                    &mut hud
                ));
                assert!(out[3..6].eq_ignore_ascii_case(b"tea"));
                assert_eq!(&out[..3], &expected[..3]);
                assert_eq!(&out[6..expected.len()], &expected[6..]);
                assert_eq!(out[expected.len()], 0);
                // Tea is shared across surfaces. Discount has its own slot.
                assert_eq!(service.revision, 2);
                break;
            }
            worker.tick(Page::Cp1251, mode, &root, &mut router, &mut service);
            std::thread::sleep(Duration::from_millis(2));
        }
        crate::surfaces::invalidate_translations();
        assert!(!draw(0, 1, &mut out));
        configure(false);
        assert!(!draw(2048, 1, &mut out));
    }
}
