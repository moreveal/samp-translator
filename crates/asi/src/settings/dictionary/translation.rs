//! A manual whole-book conversion runs separately from chat. Only Apply writes to disk.
use super::*;
use std::collections::VecDeque;

pub(super) struct Review {
    original: Book,
    pub(super) translated: Book,
}

impl Review {
    fn new(original: Book, answers: &BTreeMap<String, String>) -> Option<Self> {
        let mut translated = Book::default();
        for (name, [category, description]) in &original.rows {
            let c = answers.get(category)?;
            let d = answers.get(description)?.trim().to_lowercase();
            if !clean(c, 96) || !clean(&d, 256) {
                return None;
            }
            if let Some(icon) = original.icons.get(category) {
                translated.icons.entry(c.clone()).or_insert(*icon);
            }
            translated.rows.insert(name.clone(), [c.clone(), d]);
        }
        Some(Self {
            original,
            translated,
        })
    }

    fn merge(&self, current: &Book) -> Book {
        // Keep later edits, additions and deletions, even if learning stayed enabled.
        let mut next = current.clone();
        for (name, pair) in &self.translated.rows {
            if current.rows.get(name) == self.original.rows.get(name) {
                next.rows.insert(name.clone(), pair.clone());
                if let Some(icon) = self.translated.icons.get(&pair[0]) {
                    next.icons.entry(pair[0].clone()).or_insert(*icon);
                }
            }
        }
        next
    }
}

impl State {
    pub(super) fn cancel_translation(&mut self) {
        if self.review.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
        self.pending = None;
        self.translating = false;
        self.progress = 0;
        self.error = false;
    }

    pub(super) fn apply_translation(&mut self) -> bool {
        let Some(review) = &self.review else {
            return false;
        };
        if !self.save(review.merge(&self.book)) {
            return false;
        }
        self.review = None;
        self.progress = 0;
        true
    }
}

struct Job {
    worker: Service,
    original: Book,
    pending: VecDeque<String>,
    answers: BTreeMap<String, String>,
    last_progress: Instant,
}

impl Job {
    fn start(root: &Path, mode: usize, engine: usize, original: Book) -> Option<Self> {
        let pair = MODES[mode].0;
        let worker = if engine == 0 {
            Service::launch(root.into(), pair, false)?
        } else {
            let route = crate::online::dictionary_route(engine, pair)?;
            let mut worker = Service::network(root.into(), pair, route)?;
            worker.remote = Some(engine);
            worker
        };
        let pending = original
            .rows
            .values()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Some(Self {
            worker,
            original,
            pending,
            answers: BTreeMap::new(),
            last_progress: Instant::now(),
        })
    }

    fn advance(&mut self) -> Result<u8, ()> {
        if self.last_progress.elapsed() >= Duration::from_secs(90) || !self.worker.poll() {
            return Err(());
        }
        // Drain completed strings before the worker's bounded cache can evict them.
        // The small window also lets capable providers batch distinct descriptions.
        let mut i = 0;
        for _ in 0..16 {
            let Some(text) = self.pending.get(i) else {
                break;
            };
            if self.worker.failed.contains(text) {
                return Err(());
            }
            if let Some(answer) = self.worker.cache.get(text) {
                self.answers
                    .insert(self.pending.remove(i).unwrap(), answer.clone());
                self.last_progress = Instant::now();
            } else {
                self.worker.request(text);
                i += 1;
            }
        }
        Ok((100 * self.answers.len() / (self.answers.len() + self.pending.len()).max(1)) as u8)
    }
}

#[derive(Default)]
pub struct Translator(Option<Job>);
impl Translator {
    pub fn tick(&mut self, root: &Path) {
        let mut st = STATE.lock().unwrap();
        if !st.translating {
            drop(st);
            self.0 = None;
            return;
        }
        let pending = st
            .pending
            .take()
            .map(|(mode, engine)| (mode, engine, st.book.clone()));
        let profile = st.profile;
        drop(st);
        if let Some((mode, engine, original)) = pending {
            self.0 = Job::start(root, mode, engine, original);
        }
        let progress = self.0.as_mut().and_then(|job| job.advance().ok());
        let review = match progress {
            Some(100) => self
                .0
                .take()
                .and_then(|job| Review::new(job.original, &job.answers)),
            None => {
                self.0 = None;
                None
            }
            _ => None,
        };
        let mut st = STATE.lock().unwrap();
        if st.profile != profile || st.pending.is_some() || !st.translating {
            return;
        }
        st.progress = progress.unwrap_or_default();
        if self.0.is_none() {
            st.translating = false;
            st.error = review.is_none();
            st.review = review;
            st.revision = st.revision.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn local_dictionary_conversion_deduplicates_and_waits_for_apply() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mode = MODES.iter().position(|m| m.0 == "en-ru").unwrap();
        let mut book = Book::default();
        book.rows
            .insert("/pay".into(), ["Money".into(), "Give money".into()]);
        book.rows
            .insert("/cash".into(), ["Money".into(), "Check balance".into()]);
        let mut job = Job::start(&root, mode, 0, book.clone()).unwrap();
        assert_eq!(job.pending.len(), 3);
        while job.advance().unwrap() < 100 {
            std::thread::sleep(Duration::from_millis(10));
        }
        let path = root
            .join(format!("book-local-{}", std::process::id()))
            .join("commands.json");
        let mut state = State {
            path: Some(path.clone()),
            ..Default::default()
        };
        assert!(state.save(book));
        state.review = Review::new(job.original, &job.answers);
        assert!(state.review.is_some());
        assert_eq!(
            State::open(Some(path.clone()), 1, 0).book.rows["/cash"][0],
            "Money"
        );
        assert!(state.apply_translation());
        let saved = State::open(Some(path), 1, 1);
        assert_eq!(saved.book.rows.len(), 2);
        assert_eq!(saved.book.rows["/cash"][0], saved.book.rows["/pay"][0]);
        assert_ne!(saved.book.rows["/cash"][0], "Money");
        assert_ne!(saved.book.rows["/pay"][1], "Give money");
    }

    #[test]
    fn whole_book_requires_complete_answers_and_keeps_later_edits() {
        let mut book = Book::default();
        book.icons.insert("Money".into(), 1);
        for cmd in ["/pay", "/give", "/send"] {
            book.rows.insert(cmd.into(), ["Money".into(), "Pay".into()]);
        }
        let mut answers = BTreeMap::from([("Money".into(), "Деньги".into())]);
        assert!(Review::new(book.clone(), &answers).is_none());
        answers.insert("Pay".into(), "a".repeat(257));
        assert!(Review::new(book.clone(), &answers).is_none());
        answers.insert("Pay".into(), "Передать деньги".into());
        let review = Review::new(book.clone(), &answers).unwrap();
        assert_eq!(book.rows["/pay"][0], "Money");
        book.rows.remove("/send");
        book.hidden.insert("/send".into());
        book.rows.get_mut("/give").unwrap()[1] = "Edited".into();
        book.rows
            .insert("/new".into(), ["Other".into(), "New".into()]);
        let result = review.merge(&book);
        assert_eq!(result.rows["/pay"], ["Деньги", "передать деньги"]);
        assert_eq!(result.icons["Деньги"], 1);
        assert_eq!(result.rows["/give"][1], "Edited");
        assert_eq!(result.rows["/new"][0], "Other");
        assert!(result.hidden.contains("/send") && !result.rows.contains_key("/send"));
    }
}
