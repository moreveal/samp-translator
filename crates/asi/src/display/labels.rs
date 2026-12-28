//! Live subscriptions for one local label pool. Content is shared only inside
//! the current decoder/model epoch. No client addresses leave the draw call.
use super::{Ready, Surface, translation_epoch};
use crate::pipeline::{self, Answer, Engine, Output};
use samp_text::{Document, Kind, Page};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    sync::{Arc, LazyLock, RwLock},
    time::{Duration, Instant},
};

pub const COUNT: usize = 2048;

// Keep only completed model queries. The draw thread reruns the same typed
// renderer with no worker access, so the current document supplies all values
// and colors. An unseen phrase or contextual number still takes the full path.
const QUERIES: usize = 128;
pub(super) const MAX_DYNAMIC: usize = 1024;
static WARM: LazyLock<RwLock<Warm>> = LazyLock::new(Default::default);

pub(super) fn clear_replay() {
    if let Ok(mut warm) = WARM.write() {
        *warm = Warm::default();
    }
}

#[derive(Default)]
struct Warm {
    epoch: u32,
    preserve_styles: bool,
    languages: (String, String),
    align: pipeline::Alignment,
    // None records a rejected alignment. A warm replay must reach the
    // successful whole-phrase fallback without waiting for another probe.
    answers: HashMap<Arc<str>, Option<String>>,
    order: VecDeque<Arc<str>>,
}

impl Engine for &Warm {
    fn query(&mut self, key: &str, _: bool) -> Answer<'_> {
        match self.answers.get(key) {
            Some(Some(value)) => Answer::Final(value),
            Some(None) => Answer::Failed,
            None => Answer::Pending,
        }
    }
    fn alignment(&self) -> pipeline::Alignment {
        self.align
    }
    fn preserve_styles(&self) -> bool {
        self.preserve_styles
    }
    fn languages(&self) -> (&str, &str) {
        (&self.languages.0, &self.languages.1)
    }
}

pub(super) fn replay(kind: Surface, page: Page, bytes: &[u8]) -> Option<Output> {
    if bytes.len() > MAX_DYNAMIC || !bytes.iter().any(u8::is_ascii_digit) {
        return None;
    }
    let warm = WARM.try_read().ok()?;
    if warm.epoch != translation_epoch() {
        return None;
    }
    let doc = kind.document(bytes, page).ok()?;
    if !doc.spans().any(|(kind, _)| kind == Kind::Number) {
        return None;
    }
    let value = pipeline::render(&doc, &mut &*warm, Surface::Label.route(), false);
    (matches!(value, Output::Final(_)) && warm.epoch == translation_epoch()).then_some(value)
}

pub(super) struct Capture<'a, E> {
    engine: &'a mut E,
    queries: Vec<(String, Option<String>)>,
}

impl<E: Engine> Engine for Capture<'_, E> {
    fn languages(&self) -> (&str, &str) {
        self.engine.languages()
    }
    fn surface(&mut self, source: u16) {
        self.engine.surface(source)
    }
    fn preserve_styles(&self) -> bool {
        self.engine.preserve_styles()
    }
    fn query(&mut self, key: &str, live: bool) -> Answer<'_> {
        let answer = self.engine.query(key, live);
        if self.queries.len() < 32 && key.len() <= 2048 {
            let value = match &answer {
                Answer::Final(text) if key.len() + text.len() <= 2048 => Some((*text).to_owned()),
                Answer::Failed if key.starts_with(crate::alignment::ALIGNED) => None,
                _ => return answer,
            };
            self.queries.push((key.to_owned(), value));
        }
        answer
    }
    fn boundary(&mut self, source: u16, doc: &Document) -> Option<usize> {
        self.engine.boundary(source, doc)
    }
    fn observer(&mut self) -> Option<&mut crate::structure::Observer> {
        self.engine.observer()
    }
    fn alignment(&self) -> pipeline::Alignment {
        self.engine.alignment()
    }
}

impl<'a, E: Engine> Capture<'a, E> {
    pub fn new(engine: &'a mut E) -> Self {
        Self {
            engine,
            queries: Vec::new(),
        }
    }
    pub fn commit(self, epoch: u32) {
        if self.queries.is_empty() {
            return;
        }
        let align = self.engine.alignment();
        let preserve_styles = self.engine.preserve_styles();
        let languages = self.engine.languages();
        if WARM.read().is_ok_and(|warm| {
            warm.epoch == epoch
                && warm.preserve_styles == preserve_styles
                && (&*warm).languages() == languages
                && warm.align == align
                && self
                    .queries
                    .iter()
                    .all(|(key, value)| warm.answers.get(key.as_str()) == Some(value))
        }) {
            return;
        }
        let Ok(mut warm) = WARM.write() else { return };
        if epoch != translation_epoch() {
            return;
        }
        if warm.epoch != epoch || warm.align != align
            || warm.preserve_styles != preserve_styles || (&*warm).languages() != languages
        {
            *warm = Warm {
                epoch,
                preserve_styles,
                languages: (languages.0.into(), languages.1.into()),
                align,
                ..Default::default()
            };
        }
        for (key, value) in self.queries {
            if let Some(old) = warm.answers.get_mut(key.as_str()) {
                *old = value;
                continue;
            }
            if warm.answers.len() >= QUERIES
                && let Some(old) = warm.order.pop_front()
            {
                warm.answers.remove(&old);
            }
            let key: Arc<str> = key.into();
            warm.order.push_back(key.clone());
            warm.answers.insert(key, value);
        }
    }
}

// D3D9 uses row vectors. Reject orthographic HUD passes, identity/reset
// views, shear and scaling before inverting the rigid camera transform.
pub(super) fn camera(view: &[f32; 16], projection: &[f32; 16]) -> Option<[f32; 3]> {
    if !view.iter().chain(projection).all(|x| x.is_finite())
        || projection[15] != 0.
        || projection[11].abs() != 1.
        || projection[14] == 0.
        || projection[0] <= 0.
        || projection[5] <= 0.
        || view[15] != 1.
        || [3, 7, 11].iter().any(|&i| view[i] != 0.)
        || view[12..15] == [0.; 3]
    {
        return None;
    }
    let dot = |a: usize, b: usize| {
        (0..3)
            .map(|k| view[a * 4 + k] * view[b * 4 + k])
            .sum::<f32>()
    };
    for i in 0..3 {
        for j in 0..=i {
            let expected = if i == j { 1. } else { 0. };
            if (dot(i, j) - expected).abs() > 0.001 {
                return None;
            }
        }
    }
    let eye = [0, 1, 2].map(|i| -dot(i, 3));
    eye.iter().all(|v| v.is_finite()).then_some(eye)
}

#[derive(Default)]
struct Slot {
    generation: u64,
    revision: u64,
    raw: Option<Arc<[u8]>>,
    distance: Option<u32>,
}
struct Entry {
    users: usize,
    ready: Option<Ready>,
}
#[derive(Default)]
pub(super) struct Labels {
    slots: Vec<Slot>,
    entries: HashMap<Arc<[u8]>, Entry>,
    waiting: VecDeque<Arc<[u8]>>,
    ranked: BTreeSet<(u32, usize)>,
    picks: u8,
    pub eye: Option<([f32; 3], Instant)>,
    cursor: usize,
    turns: u8,
}

impl Labels {
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn advance(&mut self, step: usize) {
        self.cursor = (self.cursor + step) % COUNT;
    }
    pub fn ticket(&self, raw: &[u8]) -> Option<Arc<[u8]>> {
        self.entries.get_key_value(raw).map(|(key, _)| key.clone())
    }
    // Return the previous subscription only when the last user has left.
    pub fn update(&mut self, id: usize, raw: Option<&[u8]>) -> Option<Arc<[u8]>> {
        let mut removed = None;
        if self.slots.is_empty() {
            self.slots.resize_with(COUNT, Slot::default);
        }
        let slot = &mut self.slots[id];
        if slot.raw.as_deref() == raw {
            return None;
        }
        if let Some(distance) = slot.distance.take() {
            self.ranked.remove(&(distance, id));
        }
        if let Some(old) = slot.raw.take() {
            let item = self.entries.get_mut(&old).unwrap();
            item.users -= 1;
            if item.users == 0 {
                if item.ready.is_none() {
                    self.waiting.retain(|v| !Arc::ptr_eq(v, &old));
                }
                self.entries.remove(&old);
                removed = Some(old);
            }
        } else {
            slot.generation = slot.generation.wrapping_add(1);
            slot.revision = 0;
        }
        slot.revision = slot.revision.wrapping_add(1);
        let Some(raw) = raw else { return removed };
        let key = if let Some((key, _)) = self.entries.get_key_value(raw) {
            key.clone()
        } else {
            let key: Arc<[u8]> = raw.into();
            self.waiting.push_back(key.clone());
            self.entries.insert(
                key.clone(),
                Entry {
                    users: 0,
                    ready: None,
                },
            );
            key
        };
        self.entries.get_mut(&key).unwrap().users += 1;
        slot.raw = Some(key);
        removed
    }
    pub fn get(&self, raw: &[u8]) -> Option<&Ready> {
        self.entries.get(raw)?.ready.as_ref()
    }
    // At most one key per pool slot. Identical text can have several
    // positions, so moving one owner never erases another owner's rank.
    pub fn rank(&mut self, id: usize, position: Option<[f32; 3]>) {
        let slot = &mut self.slots[id];
        let next = position
            .filter(|_| {
                slot.raw
                    .as_ref()
                    .is_some_and(|k| self.entries[k].ready.is_none())
            })
            .zip(self.eye)
            .map(|(p, (eye, _))| (0..3).map(|i| (p[i] - eye[i]).powi(2)).sum::<f32>())
            .filter(|v| v.is_finite())
            .map(f32::to_bits);
        if slot.distance == next {
            return;
        }
        if let Some(old) = slot.distance {
            self.ranked.remove(&(old, id));
        }
        slot.distance = next;
        if let Some(distance) = next {
            self.ranked.insert((distance, id));
        }
    }
    pub fn next(&mut self, reserved: bool) -> Option<Arc<[u8]>> {
        if reserved {
            self.turns = self.turns.wrapping_add(1);
            if !self.turns.is_multiple_of(8) {
                return None;
            }
        }
        self.waiting.front()?;
        self.picks = self.picks.wrapping_add(1);
        // Keep every fourth selection FIFO even with constant near arrivals.
        if !self.picks.is_multiple_of(4)
            && self
                .eye
                .is_some_and(|(_, at)| at.elapsed() < Duration::from_millis(250))
        {
            while let Some(&(_, id)) = self.ranked.first() {
                let slot = &mut self.slots[id];
                if let Some(key) = &slot.raw
                    && self.entries[key].ready.is_none()
                {
                    return Some(key.clone());
                }
                self.ranked.pop_first();
                slot.distance = None;
            }
        }
        self.waiting.front().cloned()
    }
    pub fn complete(
        &mut self,
        raw: &[u8],
        ticket: Option<&Arc<[u8]>>,
        value: Ready,
    ) -> Result<(), Ready> {
        if let Some((key, _)) = self.entries.get_key_value(raw)
            && ticket.is_none_or(|old| Arc::ptr_eq(old, key))
        {
            if self.waiting.front().is_some_and(|v| Arc::ptr_eq(v, key)) {
                self.waiting.pop_front();
            } else {
                self.waiting.retain(|v| !Arc::ptr_eq(v, key));
            }
            self.entries.get_mut(raw).unwrap().ready = Some(value);
            Ok(())
        } else {
            Err(value)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warm_label_reuses_a_refused_alignment_with_fresh_numbers() {
        struct Refused;
        impl Engine for Refused {
            fn alignment(&self) -> pipeline::Alignment {
                pipeline::Alignment::Colors
            }
            fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
                match text {
                    "\x1eЧасы: \x1fСегодня:" => Answer::Failed,
                    "Часы: Сегодня:" => Answer::Final("Hours: Today:"),
                    _ => panic!("Unexpected request"),
                }
            }
        }
        let _lock = crate::surfaces::tests::FIXTURE.lock().unwrap();
        clear_replay();
        let doc = Document::new(
            "{0099FF}Часы: {FFCC00}Сегодня: 0".as_bytes(),
            Page::Utf8,
            &[],
        )
        .unwrap();
        let mut engine = Refused;
        let mut capture = Capture::new(&mut engine);
        let result = pipeline::render(&doc, &mut capture, Surface::Label.route(), false);
        assert_eq!(result.tagged(0).as_deref(), Some("Hours: Today: {FFCC00}0"));
        capture.commit(translation_epoch());
        let next = "{0099FF}Часы: {00FF00}Сегодня: 17";
        assert_eq!(
            replay(Surface::Label, Page::Utf8, next.as_bytes())
                .unwrap()
                .tagged(0)
                .as_deref(),
            Some("Hours: Today: {00FF00}17")
        );
        clear_replay();
        assert!(replay(Surface::Label, Page::Utf8, next.as_bytes()).is_none());
    }

    #[test]
    fn changing_utf8_label_values_reuses_completed_fragments() {
        struct Model;
        impl Engine for Model {
            fn query(&mut self, text: &str, _: bool) -> Answer<'_> {
                match text {
                    "progresso" => Answer::Final("progress"),
                    "metros" => Answer::Final("meters"),
                    "aguarde" => Answer::Pending,
                    _ => panic!("Unexpected request: {text}"),
                }
            }
        }
        let _lock = crate::surfaces::tests::FIXTURE.lock().unwrap();
        clear_replay();
        let kind = Surface::Utf8Label;
        let doc = kind.document(b"10% progresso\n2.5 metros\naguarde", Page::Utf8).unwrap();
        let mut model = Model;
        let mut capture = Capture::new(&mut model);
        assert!(matches!(
            pipeline::render(&doc, &mut capture, kind.route(), false),
            Output::Pending
        ));
        capture.commit(translation_epoch());
        let mut queue = crate::surfaces::Queue::default();
        assert_eq!(
            queue.cached_presentation(kind, b"20% progresso\n3.75 metros", 0).as_deref(),
            Some("20% progress\n3.75 meters")
        );
        assert!(queue.pending.is_empty());
        assert!(replay(kind, Page::Utf8, b"30% progresso\naguarde").is_none());
        clear_replay();
    }

    #[test]
    fn perspective_camera_rejects_ui_and_invalid_transforms() {
        let mut view = [
            0., 1., 0., 0., -1., 0., 0., 0., 0., 0., 1., 0., 4., -3., -2., 1.,
        ];
        let projection = [
            1., 0., 0., 0., 0., 2., 0., 0., 0., 0., 1.01, 1., 0., 0., -0.1, 0.,
        ];
        assert_eq!(camera(&view, &projection), Some([3., 4., 2.]));
        assert_eq!(camera(&view, &view), None);
        view[0] = 0.1;
        assert_eq!(camera(&view, &projection), None);
        view[0] = f32::NAN;
        assert_eq!(camera(&view, &projection), None);
    }

    #[test]
    fn nearest_live_owner_and_unknown_distance_progress() {
        let mut pool = Labels::default();
        pool.eye = Some(([0.; 3], Instant::now()));
        for (id, name) in ["unknown", "far", "moving", "shared", "shared"]
            .iter()
            .enumerate()
        {
            pool.update(id, Some(name.as_bytes()));
        }
        pool.rank(0, Some([f32::NAN; 3]));
        pool.rank(1, Some([100.; 3]));
        pool.rank(2, Some([5.; 3]));
        pool.rank(3, Some([1.; 3]));
        pool.rank(4, Some([9.; 3]));
        assert_eq!(&*pool.next(false).unwrap(), b"shared");
        pool.update(3, None);
        assert_eq!(&*pool.next(false).unwrap(), b"moving");
        pool.rank(2, Some([12.; 3]));
        assert_eq!(&*pool.next(false).unwrap(), b"shared");
        assert_eq!(&*pool.next(false).unwrap(), b"unknown");
        pool.eye = None;
        assert_eq!(&*pool.next(false).unwrap(), b"unknown");
        pool.eye = Some(([0.; 3], Instant::now()));
        for expected in [b"shared".as_slice(), b"moving", b"unknown", b"far"] {
            let key = pool.next(false).unwrap();
            assert_eq!(&*key, expected);
            assert!(
                pool.complete(&key, Some(&key), Ready::Text("ready".into()))
                    .is_ok()
            );
        }
        assert!(pool.next(false).is_none());
    }

    #[test]
    fn background_share_reuse_and_cancellation() {
        let mut pool = Labels::default();
        for id in 0..COUNT {
            pool.update(id, Some(&id.to_le_bytes()));
        }
        let old = pool.next(false).unwrap();
        pool.update(0, None);
        pool.update(0, Some(&old));
        assert!(
            pool.complete(&old, Some(&old), Ready::Text("late".into()))
                .is_err()
        );
        assert_eq!(pool.slots[0].generation, 2);
        let shared = pool.next(false).unwrap();
        pool.update(2, Some(&shared));
        pool.update(1, None);
        assert!(
            pool.complete(&shared, Some(&shared), Ready::Text("shared".into()))
                .is_ok()
        );
        assert!(pool.get(&shared).is_some());
        for _ in 0..8 * COUNT {
            if let Some(key) = pool.next(true) {
                assert!(
                    pool.complete(&key, Some(&key), Ready::Text("ready".into()))
                        .is_ok()
                );
            }
        }
        assert!(pool.next(false).is_none());
        assert_eq!(pool.entries.len(), COUNT - 1);
        assert!(pool.entries.values().all(|e| e.ready.is_some()));
    }
}
