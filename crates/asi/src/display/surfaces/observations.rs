//! Original bytes only. Keep the draw callbacks bounded and decode on the session thread.
use super::*;
use samp_text::glyphs;

static LISTENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Input {
    ServerChat,
    Draw(Surface),
    Screen(glyphs::Surface, bool),
    Browser,
}

#[derive(Clone)]
pub(crate) struct Sample {
    input: Input,
    raw: Arc<[u8]>,
}

impl Sample {
    pub(crate) fn server_bytes(&self) -> Option<&[u8]> {
        match self.input {
            Input::Draw(Surface::Dialog | Surface::Bubble | Surface::Label | Surface::Material) => {
                Some(&self.raw)
            }
            _ => None,
        }
    }

    pub(crate) fn observe(&self, page: Page, evidence: &mut crate::language::Evidence) -> bool {
        let doc = match self.input {
            Input::ServerChat => Document::new(&self.raw, page, &[]),
            Input::Draw(kind) => kind.document(&self.raw, page),
            Input::Browser => Document::new(&self.raw, Page::Utf8, &[]),
            Input::Screen(surface, utf8) => {
                let page = if utf8 { Page::Utf8 } else { page };
                return glyphs::decode(surface, &self.raw, page, None, |_| glyphs::Reading::Plain)
                    .ok()
                    .flatten()
                    .is_some_and(|decoded| evidence.observe(decoded.document()));
            }
        };
        doc.is_ok_and(|d| evidence.observe(&d))
    }

    pub(crate) fn route(&self) -> u16 {
        match self.input {
            Input::ServerChat => 1,
            Input::Draw(kind) => kind.route(),
            Input::Screen(..) => 16,
            Input::Browser => 32,
        }
    }
}

#[derive(Default)]
pub(super) struct Samples {
    recent: VecDeque<Sample>,
    pub(super) pending: VecDeque<Sample>,
}

impl Queue {
    fn collect(&mut self, input: Input, bytes: &[u8]) {
        if self.flags & crate::preferences::LEARNING == 0
            || !(12..=8192).contains(&bytes.len())
            || self.samples.pending.len() >= 64
            || bytes.contains(&0)
            || self
                .samples
                .recent
                .iter()
                .rev()
                .any(|s| s.input == input && &*s.raw == bytes)
        {
            return;
        }
        let sample = Sample {
            input,
            raw: bytes.into(),
        };
        if self.samples.recent.len() == 128 {
            self.samples.recent.pop_front();
        }
        self.samples.recent.push_back(sample.clone());
        self.samples.pending.push_back(sample);
    }

    pub(super) fn collect_draw(&mut self, kind: Surface, bytes: &[u8]) {
        // A chat draw can be a local notice, a replay or a translated copy.
        if kind != Surface::Chat {
            self.collect(Input::Draw(kind), bytes);
        }
    }
}

pub(super) fn configure(flags: u32) {
    LISTENING.store(flags & crate::preferences::LEARNING != 0, Ordering::Release);
}

pub(crate) fn listening() -> bool {
    LISTENING.load(Ordering::Acquire)
}

// Only AddMessage (ClientMessage) and AddChatMessage (Chat / remote player).
// AddInfoMessage and AddDebugMessage join the same ring below these publishers.
pub(crate) fn server_chat(bytes: &[u8]) {
    if listening()
        && let Ok(mut q) = QUEUE.try_lock()
    {
        q.collect(Input::ServerChat, bytes);
    }
}

pub(crate) fn screen(surface: glyphs::Surface, utf8: bool, bytes: &[u8]) {
    if listening()
        && let Ok(mut q) = QUEUE.try_lock()
    {
        q.collect(Input::Screen(surface, utf8), bytes);
    }
}

pub(crate) fn browser(epoch: u32, bytes: &[u8]) {
    if listening()
        && let Ok(mut q) = QUEUE.try_lock()
        && cef_epoch() == epoch
    {
        q.collect(Input::Browser, bytes);
    }
}

pub(crate) fn take() -> VecDeque<Sample> {
    QUEUE
        .lock()
        .map(|mut q| std::mem::take(&mut q.samples.pending))
        .unwrap_or_default()
}

#[test]
fn server_deliveries_only_even_when_translation_is_paused() {
    let mut q = Queue {
        flags: crate::preferences::LEARNING,
        ..Queue::default()
    };
    let messages = [
        "Veuillez patienter pendant la vérification de votre compte.",
        "Vous devez choisir un personnage avant de pouvoir continuer.",
        "Pour terminer votre inscription, vous devez confirmer votre adresse.",
        "Il est impossible de rejoindre cette partie sans avoir choisi votre personnage.",
    ];
    for text in messages {
        q.collect_draw(Surface::Chat, text.as_bytes());
    }
    assert!(q.samples.pending.is_empty());
    let mut evidence = crate::language::Evidence::default();
    for (i, text) in messages.iter().enumerate() {
        for _ in 0..2 {
            q.collect(Input::ServerChat, text.as_bytes());
        }
        let sample = q.samples.pending.pop_front().unwrap();
        assert_eq!(sample.route(), 1);
        assert!(sample.observe(Page::Utf8, &mut evidence));
        assert_eq!(evidence.initial(), Some("fr"));
        assert_eq!(evidence.winner(), (i == 3).then_some("fr"));
        assert!(q.samples.pending.is_empty());
    }
    for kind in [
        Surface::Dialog,
        Surface::Bubble,
        Surface::Label,
        Surface::Material,
        Surface::Utf8Bubble,
        Surface::Utf8Label,
    ] {
        q.collect_draw(kind, messages[0].as_bytes());
    }
    q.collect(
        Input::Screen(glyphs::Surface::GameText, false),
        messages[1].as_bytes(),
    );
    q.collect(Input::Browser, messages[2].as_bytes());
    assert_eq!(q.samples.pending.len(), 8);
    assert!(q.pending.is_empty());
}
