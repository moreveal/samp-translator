//! Worker selection and ownership changes for one game session.
use crate::{
    accelerator::Manager,
    online::{Changes, Session},
    service::Service,
    surfaces::Reverse,
    view::MODES,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Translators {
    service: Option<Service>,
    reverse: Option<Reverse>,
    gpu: Manager,
    online: Session,
    gpu_active: bool,
    last_recovery: Option<Instant>,
}

pub(super) struct RouteUpdate {
    pub(super) changes: Changes,
    change_in: bool,
    change_out: bool,
    was_gpu: [bool; 2],
}

pub(super) struct WorkerSettings {
    pub(super) mode: usize,
    pub(super) demo: bool,
    pub(super) active: bool,
    pub(super) outgoing_enabled: bool,
    pub(super) restart: bool,
    pub(super) outgoing_toggled: bool,
}

pub(super) struct ActiveWorkers<'a> {
    pub(super) forward: Option<&'a mut Service>,
    pub(super) reverse: &'a mut Option<Reverse>,
}

impl ActiveWorkers<'_> {
    pub(super) fn status(&self, active: bool) -> i32 {
        match &self.forward {
            Some(worker) if !worker.ready => worker.status(),
            Some(_) => self
                .reverse
                .as_ref()
                .map_or(0, |worker| match worker.status() {
                    0 => 0,
                    status => status + 128,
                }),
            None if active => -1,
            _ => 0,
        }
    }
}

impl Translators {
    pub(super) fn new(root: &Path, preferences: Option<&Path>) -> Self {
        Self {
            service: None,
            reverse: None,
            gpu: Manager::new(root),
            online: Session::new(preferences),
            gpu_active: false,
            last_recovery: None,
        }
    }

    pub(super) fn reset_connection(&mut self) {
        self.reset_direction();
        self.gpu.pair = None;
    }

    pub(super) fn reset_direction(&mut self) {
        self.last_recovery = None;
        self.reverse = None;
        self.service = None;
    }

    pub(super) fn reset_decoder(&mut self) {
        if let Some(worker) = &mut self.service {
            worker.reset_decoder();
        }
        if let Some(reverse) = &mut self.reverse {
            reverse.inner().reset_decoder();
        }
        if let Some((worker, reverse)) = &mut self.gpu.pair {
            worker.reset_decoder();
            if let Some(reverse) = reverse {
                reverse.inner().reset_decoder();
            }
        }
    }

    pub(super) fn update_routes(
        &mut self,
        root: &Path,
        mode: usize,
        object_text: bool,
    ) -> RouteUpdate {
        let owners = [self.online.owner(false), self.online.owner(true)];
        let was_gpu = [
            self.gpu_active && !self.online.enabled(false),
            self.gpu_active && !self.online.enabled(true),
        ];
        self.online.set_object_text(object_text);
        let changes = self.online.tick(root, mode);
        RouteUpdate {
            changes,
            change_in: owners[0] != self.online.owner(false),
            change_out: owners[1] != self.online.owner(true),
            was_gpu,
        }
    }

    pub(super) fn advance(
        &mut self,
        root: &Path,
        route_update: RouteUpdate,
        settings: WorkerSettings,
    ) -> Option<Changes> {
        let RouteUpdate {
            changes: routes,
            change_in,
            change_out,
            was_gpu,
        } = route_update;
        let WorkerSettings {
            mode,
            demo,
            active,
            outgoing_enabled,
            restart,
            outgoing_toggled,
        } = settings;
        if routes.incoming() {
            if let Some(worker) = &mut self.service {
                worker.invalidate_paths(routes.0);
            }
            if let Some((worker, _)) = &mut self.gpu.pair {
                worker.invalidate_paths(routes.0);
            }
        }
        if routes.outgoing() {
            if let Some(back) = &mut self.reverse {
                back.inner().invalidate_paths(routes.0);
            }
            if let Some((_, Some(back))) = &mut self.gpu.pair {
                back.inner().invalidate_paths(routes.0);
            }
        }
        if !active {
            self.service = None;
        } else if change_in || (self.service.is_none() && (restart || routes.incoming())) {
            let mut next = self.online.launch(root, MODES[mode].0, false);
            if let (Some(next), Some(old)) = (&mut next, &mut self.service) {
                next.take_paths(old, routes.0 & 1 == 0);
            }
            self.service = next;
        }
        if !active || !outgoing_enabled {
            self.reverse = None;
        } else if change_out
            || (self.reverse.is_none() && (restart || routes.outgoing() || outgoing_toggled))
        {
            let mut next = self.online.launch(root, MODES[mode].1, true);
            if let (Some(next), Some(old)) = (&mut next, &mut self.reverse) {
                next.take_paths(old.inner(), false);
            }
            self.reverse = next.map(crate::surfaces::Reverse::shared);
        }
        // Move remote requests before the old GPU owner can be released.
        let gpu_dirs = [!self.online.enabled(false), !self.online.enabled(true)];
        if let Some((forward, back)) = &mut self.gpu.pair {
            if was_gpu[0]
                && (!gpu_dirs[0] || change_in)
                && let Some(next) = &mut self.service
            {
                next.take_paths(forward, routes.0 & 1 == 0);
            }
            if was_gpu[1]
                && (!gpu_dirs[1] || change_out)
                && let (Some(next), Some(old)) = (&mut self.reverse, back)
            {
                next.inner().take_paths(old.inner(), false);
            }
        }
        let state = self.service.as_mut().map(|worker| {
            poll_forward(worker, &mut self.last_recovery, || {
                Service::installed(root.into(), MODES[mode].0)
            })
        });
        if state == Some(Forward::Failed)
            && let Some(worker) = &self.service
        {
            if let Some(id) = worker.remote {
                crate::online::observe(
                    id,
                    &crate::contract::Reply {
                        status: 13,
                        ..Default::default()
                    },
                );
            }
            self.service = None;
            let _ = std::fs::write(
                root.join("status.txt"),
                "Model download or worker failure. Retry in settings.",
            );
        }
        let use_gpu = self
            .gpu
            .tick(root, mode, active && (gpu_dirs[0] || gpu_dirs[1]), demo);
        if use_gpu && let Some((forward, back)) = &mut self.gpu.pair {
            if gpu_dirs[0]
                && (!was_gpu[0] || change_in)
                && let Some(previous) = &mut self.service
            {
                forward.take_paths(previous, self.online.local_paths().0 & 1 == 0);
            }
            if gpu_dirs[1]
                && (!was_gpu[1] || change_out)
                && let (Some(previous), Some(next)) = (&mut self.reverse, back)
            {
                next.inner().take_paths(previous.inner(), false);
            }
        }
        if use_gpu == self.gpu_active {
            // Invalidate failed incoming subscriptions, never replay a send.
            return (state == Some(Forward::Restarted) && !use_gpu)
                .then(|| Changes(self.online.local_paths().0 & !(64 | 128)));
        }
        self.gpu_active = use_gpu;
        Some(self.online.local_paths())
    }

    pub(super) fn active_workers(&mut self) -> ActiveWorkers<'_> {
        if let Some((forward, reverse)) = self.gpu.pair.as_mut().filter(|_| self.gpu_active) {
            ActiveWorkers {
                forward: if self.online.enabled(false) {
                    self.service.as_mut()
                } else {
                    Some(forward)
                },
                reverse: if self.online.enabled(true) {
                    &mut self.reverse
                } else {
                    reverse
                },
            }
        } else {
            ActiveWorkers {
                forward: self.service.as_mut(),
                reverse: &mut self.reverse,
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Forward {
    Running,
    Restarted,
    Failed,
}

// A hub can still serve remote paths after the local worker exits.
// Only restart a CPU model that previously ran, using installed files.
fn poll_forward(
    worker: &mut Service,
    last_recovery: &mut Option<Instant>,
    installed: impl FnOnce() -> Option<Service>,
) -> Forward {
    let running = worker.ready && !worker.local_unavailable && worker.remote.is_none();
    let alive = worker.poll();
    if running
        && (!alive || worker.local_unavailable)
        && last_recovery.is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
    {
        *last_recovery = Some(Instant::now());
        if let Some(mut next) = installed() {
            next.hub_owner = true;
            next.take_paths(worker, true);
            *worker = next;
            return Forward::Restarted;
        }
    }
    if alive && (!running || !worker.local_unavailable || !worker.paths.is_empty()) {
        Forward::Running
    } else {
        Forward::Failed
    }
}

#[cfg(test)]
#[test]
fn disconnected_cpu_recovers_without_changing_the_page() {
    use crate::service::tests::ready_service;
    let (mut worker, _requests, replies) = ready_service(false);
    worker.hub_owner = true;
    drop(replies);
    let mut last = None;
    let (next, requests, answers) = ready_service(false);
    assert_eq!(
        poll_forward(&mut worker, &mut last, || Some(next)),
        Forward::Restarted
    );
    assert!(!worker.local_unavailable);
    worker.request("Добрый день");
    assert_eq!(requests.try_recv().unwrap().0, "Добрый день");
    answers.send("Dobar dan".into()).unwrap();
    assert!(worker.poll());
    assert_eq!(worker.cache["Добрый день"], "Dobar dan");
    drop(answers);
    assert_eq!(
        poll_forward(&mut worker, &mut last, || panic!("restart loop")),
        Forward::Failed
    );
}
