//! Observe the decoder, not the age of the translation request.
use super::*;

const SILENCE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Watch {
    pub(super) steps: Arc<AtomicU32>,
    seen: u32,
    checked: Option<Instant>,
    quiet: Duration,
}

impl Watch {
    pub(super) fn new(steps: Arc<AtomicU32>) -> Self {
        Self {
            steps,
            ..Default::default()
        }
    }

    pub(super) fn begin(&mut self, now: Instant) {
        self.checked = Some(now);
        self.quiet = Duration::ZERO;
        self.seen = self.steps.load(Ordering::Relaxed);
    }

    pub(super) fn stalled(&mut self, now: Instant) -> bool {
        if self.steps.load(Ordering::Relaxed) != self.seen {
            self.begin(now);
            return false;
        }
        if let Some(last) = self.checked.replace(now) {
            // A sleeping PC or a suspended game can't observe a stall.
            self.quiet += now
                .saturating_duration_since(last)
                .min(Duration::from_secs(1));
        }
        self.quiet >= SILENCE
    }
}

// Both directions of a GPU worker use the same pipe. A reply for one can
// be queued behind the other. Count previews and individual batch results
// as progress too. A bare tab is reserved for progress and carries no text.
pub(super) fn observe(steps: &AtomicU32, line: &str) -> bool {
    steps.fetch_add(1, Ordering::Relaxed);
    line != "\t"
}

#[derive(Default)]
pub(crate) struct Retry {
    pub(crate) due: Option<Instant>,
    failures: u8,
}

impl Retry {
    pub(crate) fn schedule(&mut self, now: Instant) {
        let delay = (1u64 << self.failures).min(30);
        self.failures = (self.failures + 1).min(5);
        self.due = Some(now + Duration::from_secs(delay));
    }

    pub(crate) fn recovering(&self) -> bool {
        self.failures != 0
    }
}

pub(super) struct CpuRestart {
    pub(super) root: PathBuf,
    pub(super) pair: &'static str,
}

impl Service {
    pub(super) fn recoverable(&self) -> bool {
        self.restart.is_some()
            && (self.retry.recovering() || (self.ready && !self.local_unavailable))
    }

    // Only the transport is replaced. Completed answers and independent
    // provider paths stay usable. Current subscribers can request the lost
    // work again. Never replay a buffered editor submission or a remote call.
    pub(super) fn supervise(
        &mut self,
        now: Instant,
        launch: impl FnOnce(PathBuf, &'static str, bool) -> Option<Service>,
    ) -> bool {
        if let Some(due) = self.retry.due {
            if now < due {
                return true;
            }
            let Some(config) = &self.restart else {
                return false;
            };
            if let Some(next) = launch(config.root.clone(), config.pair, self.beam_search) {
                self.tx = next.tx;
                self.rx = next.rx;
                self.preview = next.preview;
                self.progress = next.progress;
                self.job = next.job;
                self.watch = next.watch;
                self.cpu = next.cpu;
                self.started = now;
                self.retry.due = None;
            } else {
                self.retry.schedule(now);
            }
            return true;
        }

        if self.poll_worker() {
            return true;
        }
        if !self.recoverable() {
            return false;
        }
        // Close the job immediately, including when a second failure delays
        // the next launch. Drop lane permits and ignore all old pipe replies.
        self.job = None;
        self.cpu = None;
        self.ready = false;
        self.pending = None;
        self.obsolete = false;
        self.revision = self.revision.wrapping_add(1);
        self.retry.schedule(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::tests::ready_service;

    fn cpu() -> CpuRestart {
        CpuRestart {
            root: PathBuf::from("fixture"),
            pair: "ru-sr",
        }
    }

    #[test]
    fn slow_decoder_keeps_working_until_progress_really_stops() {
        let mut watch = Watch::default();
        let start = Instant::now();
        watch.begin(start);
        for n in 1..=600 {
            // Completed steps, partial drafts and individual batch replies.
            match n % 90 {
                30 => assert!(!observe(&watch.steps, "\t")),
                60 => assert!(observe(&watch.steps, "\tpartial")),
                0 => assert!(observe(&watch.steps, "\x1d[1,0,\"answer\"]")),
                _ => (),
            }
            assert!(!watch.stalled(start + Duration::from_secs(n)));
        }
        let resume = start + Duration::from_secs(7200);
        assert!(!watch.stalled(resume));
        watch.begin(resume);
        for n in 1..60 {
            assert!(!watch.stalled(resume + Duration::from_secs(n)));
        }
        assert!(watch.stalled(resume + SILENCE));
    }

    #[test]
    fn both_local_directions_accept_late_answers_but_network_deadlines_still_apply() {
        for shared in [false, true] {
            for reverse in [false, true] {
                let (mut worker, requests, replies) = ready_service(shared);
                worker.reverse = reverse;
                if reverse {
                    worker.draft("Late");
                } else {
                    worker.request("Late");
                }
                assert_eq!(requests.try_recv().unwrap().1, reverse);
                worker.started -= Duration::from_secs(120);
                assert!(worker.poll() && worker.busy());
                replies.send("Answer".into()).unwrap();
                assert!(worker.poll());
                assert_eq!(worker.cache["Late"], "Answer");
            }
        }
        let (mut remote, _requests, _replies) = ready_service(false);
        remote.remote = Some(1);
        remote.request("Remote");
        remote.started -= Duration::from_secs(27);
        assert!(!remote.poll());
    }

    #[test]
    fn stalled_draft_drops_its_pipe_without_replaying_the_submission() {
        let (mut worker, requests, old) = ready_service(false);
        worker.restart = Some(cpu());
        worker.draft("Old");
        assert_eq!(requests.try_recv().unwrap().0, "Old");
        let (sibling, _requests, _replies) = ready_service(false);
        worker.paths.insert(32, Box::new(sibling));
        worker.watch.quiet = SILENCE;
        assert!(worker.poll());
        assert!(!worker.ready && !worker.busy() && worker.job.is_none());
        let due = worker.retry.due.unwrap();
        old.send("Stale".into()).unwrap();
        let (next, requests, replies) = ready_service(false);
        assert!(worker.supervise(due, |_, _, _| Some(next)));
        assert!(old.send("Late".into()).is_err());
        replies.send("READY".into()).unwrap();
        assert!(worker.poll() && worker.ready && worker.paths.contains_key(&32));
        assert!(worker.cache.get("Old").is_none() && requests.try_recv().is_err());
        worker.draft("New");
        assert_eq!(requests.try_recv().unwrap().0, "New");
    }

    #[test]
    fn disconnected_cpu_recovers_without_changing_the_page() {
        let (mut worker, _requests, replies) = ready_service(false);
        worker.restart = Some(cpu());
        worker.beam_search = true;
        worker.hub_owner = true;
        drop(replies);
        assert!(worker.poll() && !worker.ready && !worker.local_unavailable);
        let mut due = worker.retry.due.unwrap();
        for delay in [2, 4, 8, 16, 30, 30] {
            assert!(
                worker.supervise(due - Duration::from_millis(1), |_, _, _| panic!(
                    "early restart"
                ))
            );
            assert!(worker.supervise(due, |_, _, _| None));
            let next = worker.retry.due.unwrap();
            assert_eq!(next - due, Duration::from_secs(delay));
            due = next;
        }
        // The replacement itself can die before READY.
        let (next, _rx, closed) = ready_service(false);
        drop(closed);
        assert!(worker.supervise(due, |_, _, _| Some(next)));
        assert!(worker.supervise(due, |_, _, _| panic!("missing backoff")));
        assert!(!worker.ready);
        let (next, requests, answers) = ready_service(false);
        assert!(
            worker.supervise(worker.retry.due.unwrap(), |root, pair, beam| {
                assert_eq!(root, cpu().root);
                assert_eq!(pair, "ru-sr");
                assert!(beam);
                Some(next)
            })
        );
        answers.send("READY".into()).unwrap();
        assert!(worker.poll() && worker.retry.recovering());
        worker.request("Добрый день");
        assert_eq!(requests.try_recv().unwrap().0, "Добрый день");
        answers.send("Dobar dan".into()).unwrap();
        assert!(worker.poll() && !worker.retry.recovering());
        assert_eq!(worker.cache["Добрый день"], "Dobar dan");
        drop(answers);
        assert!(worker.poll() && worker.retry.due.is_some());
    }

    #[test]
    fn unavailable_optional_model_does_not_start_a_retry_loop() {
        let (mut worker, _requests, replies) = ready_service(false);
        worker.restart = Some(cpu());
        worker.hub_owner = true;
        worker.ready = false;
        drop(replies);
        for _ in 0..5 {
            assert!(worker.poll() && worker.local_unavailable && !worker.retry.recovering());
        }
    }

    #[test]
    #[ignore = "requires the embedded release worker and test models"]
    fn offline_worker_survives_two_consecutive_process_exits() {
        let _models = crate::service::MODEL_FIXTURE.lock().unwrap();
        let root = PathBuf::from(std::env::var_os("SAMP_TEST_ROOT").unwrap());
        let mut worker = Service::installed(root, "ru-en").unwrap();
        worker.hub_owner = true;
        let wait = |worker: &mut Service, done: fn(&Service) -> bool| {
            let start = Instant::now();
            while !done(worker) {
                assert!(worker.poll() && start.elapsed() < Duration::from_secs(20));
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        wait(&mut worker, |s| s.ready);
        for _ in 0..2 {
            // Closing only this fixture's job terminates its private process.
            worker.job = None;
            wait(&mut worker, |s| s.retry.due.is_some());
            wait(&mut worker, |s| s.ready);
            assert!(!worker.local_unavailable && worker.job.is_some());
        }
        worker.request("Добрый день");
        wait(&mut worker, |s| s.cache.contains_key("Добрый день"));
        assert!(!worker.failed.contains("Добрый день") && !worker.retry.recovering());
        assert_ne!(worker.cache["Добрый день"], "Добрый день");
    }
}
