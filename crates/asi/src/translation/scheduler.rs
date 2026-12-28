//! One admission order for all incoming work. Individual owners retain their
//! snapshots and delivery checks. The model service owns cache and in-flight
//! request identity. No admission holds a renderer lock or waits for a reply.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Visible,
    History,
    Display,
    Labels,
    Cef,
}

use Lane::*;

// Rotate foreground, history, GTA, label and browser work independently.
// An idle lane gives its admission opportunity away immediately.
const ROTATION: [Lane; 9] = [
    Visible, History, Display, Visible, Labels, History, Visible, Display, Cef,
];
const FALLBACK: [Lane; 5] = [Visible, History, Display, Labels, Cef];

#[derive(Default)]
pub struct Scheduler {
    next: usize,
}

impl Scheduler {
    /// Each adapter is visited exactly once, including while the model is
    /// busy. Cached results and reverse-direction drafts can still progress.
    /// Return true only if the adapter actually submitted new inference.
    pub fn run(&mut self, mut visit: impl FnMut(Lane) -> bool) {
        let first = ROTATION[self.next];
        let mut started = visit(first);
        for lane in FALLBACK {
            if lane != first {
                started |= visit(lane);
            }
        }
        if started {
            self.next = (self.next + 1) % ROTATION.len();
        }
    }
}

// Keep the admission policy independent of the client and document type.
// Adapter callbacks may also use a second installed language direction.
pub struct Cycle<'a> {
    pub page: samp_text::Page,
    pub mode: usize,
    pub root: &'a std::path::Path,
    pub service: Option<&'a mut crate::service::Service>,
    pub router: &'a mut crate::language::Router,
    pub reverse: &'a mut Option<crate::surfaces::Reverse>,
    pub display: Option<&'a mut crate::gta::Worker>,
}

impl Cycle<'_> {
    pub fn dispatch(
        &mut self,
        scheduler: &mut Scheduler,
        mut history: impl FnMut(Option<&mut crate::service::Service>, &mut crate::language::Router),
    ) {
        scheduler.run(|lane| {
            let admitted = |s: &crate::service::Service| s.paths.values()
                .fold(s.admitted, |sum, child| sum.wrapping_add(child.admitted));
            let before = self.service.as_deref().map(admitted);
            let other_busy = self.router.busy();
            let svc = self.service.as_deref_mut();
            match lane {
                Visible => crate::surfaces::tick(
                    self.page,
                    self.mode,
                    svc,
                    self.root,
                    self.reverse,
                    self.router,
                ),
                Labels => crate::surfaces::labels_tick(self.page, svc),
                Cef => crate::cef::tick(svc),
                Display => {
                    if let (Some(worker), Some(display)) = (svc, self.display.as_deref_mut()) {
                        display.tick(self.page, self.mode, self.root, self.router, worker);
                    }
                }
                History => history(svc, self.router),
            }
            (before != self.service.as_deref().map(admitted))
                || (!other_busy && self.router.busy())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_actual_admission_rotates_priority_and_no_owner_is_starved() {
        let mut scheduler = Scheduler::default();
        for expected in ROTATION.into_iter().cycle().take(80) {
            for _ in 0..40 {
                let mut first = None;
                scheduler.run(|lane| {
                    first.get_or_insert(lane);
                    false
                });
                assert_eq!(first, Some(expected));
            }
            let mut visits = Vec::new();
            scheduler.run(|lane| {
                assert!(!visits.contains(&lane));
                visits.push(lane);
                visits.len() == 1
            });
            assert_eq!(visits.len(), 5);
            assert_eq!(visits[0], expected);
        }
    }

    #[test]
    fn a_single_active_owner_never_waits_for_an_empty_lane() {
        for active in FALLBACK {
            let mut scheduler = Scheduler::default();
            let mut starts = 0;
            for _ in 0..32 {
                scheduler.run(|lane| {
                    starts += usize::from(lane == active);
                    lane == active
                });
            }
            assert_eq!(starts, 32);
        }
    }
}
