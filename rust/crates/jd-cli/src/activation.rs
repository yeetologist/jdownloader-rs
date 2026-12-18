use crate::Error;
use jd_download::{
    catalog::{Catalog, Job, State},
    checkpoint::JobId,
    live_queue::{
        self, AttemptOutcome, GlobalControl, GlobalMode, JobOrderEntry, LinkStopCondition,
        LinkStopState, LiveQueueStore, Priority, QueueCoordinator, StopMark,
    },
    packages::{Package, Packages},
};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

const FORCED: &str = "forced_jobs";
pub(crate) const VARIOUS: &str = "Various files";
const FORCED_PRIORITY: i32 = 10;

fn store_error(error: live_queue::Error) -> Error {
    Error::from(io::Error::other(error))
}

#[derive(Default)]
struct View {
    order: HashMap<JobId, (usize, JobOrderEntry)>,
    mark: StopMark,
    forced: HashSet<JobId>,
    attempted: HashSet<JobId>,
    waiting: HashSet<JobId>,
}

pub(crate) struct Live {
    path: PathBuf,
    control: Option<Arc<Mutex<GlobalControl>>>,
    view: Mutex<View>,
}

impl Live {
    pub(crate) async fn load(
        root: &Path,
        control: Option<Arc<Mutex<GlobalControl>>>,
    ) -> Result<Self, Error> {
        let live = Self {
            path: root.join("live_queue.db"),
            control,
            view: Mutex::default(),
        };
        if live.path.exists() {
            let (store, _lock) = LiveQueueStore::open_exclusive(&live.path)
                .await
                .map_err(store_error)?;
            live.reload(&store).await?;
        }
        Ok(live)
    }

    fn view(&self) -> std::sync::MutexGuard<'_, View> {
        self.view.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn global(&self) -> Option<GlobalControl> {
        self.control
            .as_ref()
            .map(|c| *c.lock().unwrap_or_else(PoisonError::into_inner))
    }

    async fn reload(&self, store: &LiveQueueStore) -> Result<(), Error> {
        let order = store
            .list_jobs()
            .await
            .map_err(store_error)?
            .into_iter()
            .enumerate()
            .map(|(index, entry)| (entry.job, (index, entry)))
            .collect();
        let mark = store.stop_mark().await.map_err(store_error)?;
        let forced = store
            .get_state_value(FORCED)
            .await
            .map_err(store_error)?
            .unwrap_or_default()
            .split(',')
            .filter_map(|id| id.parse().ok().map(JobId))
            .collect();
        let mut view = self.view();
        view.order = order;
        view.mark = mark;
        view.forced = forced;
        Ok(())
    }

    pub(crate) async fn drain(
        &self,
        root: &Path,
        catalog: &Catalog,
        packages: &Packages,
        max_normal: usize,
    ) -> Result<usize, Error> {
        let Some(control) = &self.control else {
            return Ok(0);
        };
        if !self.path.exists() {
            return Ok(0);
        }
        let (store, _lock) = LiveQueueStore::open_exclusive(&self.path)
            .await
            .map_err(store_error)?;
        let active = catalog
            .list()
            .await?
            .into_iter()
            .filter(|job| job.state == State::Running)
            .map(|job| job.id)
            .collect();
        crate::schedule_watch::release_on_start(root, &store).await?;
        register(&store, catalog, packages).await?;
        let mut global = *control.lock().unwrap_or_else(PoisonError::into_inner);
        let mut coordinator = QueueCoordinator::new(root, catalog, packages, &store, &mut global);
        coordinator.active_jobs = active;
        coordinator.max_normal = max_normal.max(1);
        let report = coordinator.drain_pending(64).await.map_err(store_error)?;
        *control.lock().unwrap_or_else(PoisonError::into_inner) = global;
        if !report.forced_queue.is_empty() {
            let mut forced: Vec<JobId> = self.view().forced.iter().copied().collect();
            forced.extend(&report.forced_queue);
            forced.sort_unstable_by_key(|id| id.0);
            forced.dedup();
            let encoded: Vec<String> = forced.iter().map(|id| id.0.to_string()).collect();
            store
                .set_state_value(FORCED, &encoded.join(","))
                .await
                .map_err(store_error)?;
        }
        self.reload(&store).await?;
        Ok(report.applied)
    }

    pub(crate) fn arrange(&self, jobs: &mut [Job]) {
        let mut view = self.view();
        jobs.sort_by_key(|job| view.order.get(&job.id).map_or(usize::MAX, |(i, _)| *i));
        view.waiting = jobs
            .iter()
            .filter(|job| job.state == State::Queued)
            .map(|job| job.id)
            .collect();
    }

    fn outranked(view: &View, job: JobId, bindings: &HashMap<JobId, Package>) -> bool {
        let rank = |id: JobId| {
            if view.forced.contains(&id) {
                return FORCED_PRIORITY;
            }
            let package = Priority::from_signed(bindings.get(&id).map_or(0, |p| p.priority));
            let link = view
                .order
                .get(&id)
                .map_or(Priority::Default, |(_, entry)| entry.priority);
            live_queue::effective_priority(link, package).as_signed()
        };
        let own = rank(job);
        view.waiting.iter().any(|other| {
            *other != job
                && rank(*other) > own
                && view
                    .order
                    .get(other)
                    .is_none_or(|(_, e)| e.enabled && !e.skipped)
        })
    }

    pub(crate) fn is_forced(&self, job: JobId) -> bool {
        self.view().forced.contains(&job)
    }

    pub(crate) fn priority(&self, job: JobId, bindings: &HashMap<JobId, Package>) -> i32 {
        let view = self.view();
        if view.forced.contains(&job) {
            return FORCED_PRIORITY;
        }
        let package = Priority::from_signed(bindings.get(&job).map_or(0, |p| p.priority));
        let link = view
            .order
            .get(&job)
            .map_or(Priority::Default, |(_, entry)| entry.priority);
        live_queue::effective_priority(link, package).as_signed()
    }

    pub(crate) fn admit(
        &self,
        job: JobId,
        jobs: impl FnOnce() -> Option<Vec<Job>>,
        bindings: &HashMap<JobId, Package>,
    ) -> bool {
        let global = self.global();
        let mut view = self.view();
        view.waiting.remove(&job);
        let forced = view.forced.contains(&job);
        let entry = view.order.get(&job).map(|(_, e)| e);
        if entry.is_some_and(|e| e.skipped || (!e.enabled && !forced)) {
            return false;
        }
        if forced {
            if global.is_some_and(|g| !matches!(g.mode, GlobalMode::Running | GlobalMode::Paused)) {
                return false;
            }
            view.attempted.insert(job);
            return true;
        }
        let reached = match &view.mark {
            StopMark::None => false,
            StopMark::Hidden => true,
            _ => jobs().is_none_or(|jobs| reached(&view, &jobs, bindings)),
        };
        let allowed = global.map_or(!reached, |g| g.allows_normal_dispatch(reached))
            && !Self::outranked(&view, job, bindings);
        if allowed {
            view.attempted.insert(job);
        }
        allowed
    }

    pub(crate) fn mark_reached(&self, jobs: &[Job], bindings: &HashMap<JobId, Package>) -> bool {
        let view = self.view();
        match &view.mark {
            StopMark::None => false,
            StopMark::Hidden => true,
            _ => reached(&view, jobs, bindings),
        }
    }

    pub(crate) fn is_set(&self) -> bool {
        self.view().mark.is_set()
    }

    pub(crate) async fn clear_mark(&self) -> Result<(), Error> {
        if !self.path.exists() {
            return Ok(());
        }
        let (store, _lock) = LiveQueueStore::open_exclusive(&self.path)
            .await
            .map_err(store_error)?;
        store
            .set_stop_mark(&StopMark::None)
            .await
            .map_err(store_error)?;
        self.view().mark = StopMark::None;
        Ok(())
    }

    pub(crate) async fn finish(&self, started: &[JobId]) -> Result<(), Error> {
        let remaining: Vec<JobId> = {
            let view = self.view();
            if view.forced.is_empty() {
                return Ok(());
            }
            view.forced
                .iter()
                .copied()
                .filter(|id| !started.contains(id))
                .collect()
        };
        let (store, _lock) = LiveQueueStore::open_exclusive(&self.path)
            .await
            .map_err(store_error)?;
        let encoded: Vec<String> = remaining.iter().map(|id| id.0.to_string()).collect();
        store
            .set_state_value(FORCED, &encoded.join(","))
            .await
            .map_err(store_error)?;
        self.view().forced = remaining.into_iter().collect();
        Ok(())
    }

    pub(crate) async fn settle(
        &self,
        jobs: &[Job],
        bindings: &HashMap<JobId, Package>,
    ) -> Result<(), Error> {
        let Some(control) = &self.control else {
            return Ok(());
        };
        let reached = self.is_set() && self.mark_reached(jobs, bindings);
        if reached {
            self.clear_mark().await?;
        }
        let mut global = control.lock().unwrap_or_else(PoisonError::into_inner);
        if reached
            || matches!(
                global.mode,
                GlobalMode::StoppingGraceful | GlobalMode::StoppingSafe
            )
        {
            global.finish_stop();
        }
        Ok(())
    }

    pub(crate) fn attempted(&self) -> Vec<JobId> {
        self.view().attempted.iter().copied().collect()
    }
}

fn link_state(view: &View, job: &Job) -> LinkStopState {
    let entry = view.order.get(&job.id).map(|(_, e)| e);
    let condition = if entry.is_some_and(|e| !e.enabled) {
        LinkStopCondition::Disabled
    } else if entry.is_some_and(|e| e.skipped) {
        LinkStopCondition::Skipped
    } else if matches!(
        job.state,
        State::Completed | State::Failed | State::Cancelled
    ) {
        LinkStopCondition::Finished
    } else {
        LinkStopCondition::Active
    };
    let attempted = job.state == State::Running || view.attempted.contains(&job.id);
    LinkStopState {
        condition,
        last_attempt: attempted.then_some(AttemptOutcome::Other),
    }
}

fn reached(view: &View, jobs: &[Job], bindings: &HashMap<JobId, Package>) -> bool {
    let state = |id: JobId| {
        jobs.iter()
            .find(|job| job.id == id)
            .map(|job| link_state(view, job))
    };
    let members = |name: &str| {
        let states: Vec<LinkStopState> = jobs
            .iter()
            .filter(|job| {
                view.order.get(&job.id).map_or_else(
                    || bindings.get(&job.id).is_some_and(|p| p.name == name),
                    |(_, e)| e.package == name,
                )
            })
            .map(|job| link_state(view, job))
            .collect();
        (!states.is_empty()).then_some(states)
    };
    view.mark.is_reached(state, members)
}

pub(crate) async fn register(
    store: &LiveQueueStore,
    catalog: &Catalog,
    packages: &Packages,
) -> Result<(), Error> {
    let known: std::collections::HashSet<JobId> = store
        .list_jobs()
        .await
        .map_err(store_error)?
        .into_iter()
        .map(|entry| entry.job)
        .collect();
    let bindings = packages.assignments().await?;
    for job in catalog.list().await? {
        if known.contains(&job.id) {
            continue;
        }
        let package = bindings.get(&job.id).map_or(VARIOUS, |p| p.name.as_str());
        store
            .ensure_job(job.id, package, Priority::Default)
            .await
            .map_err(store_error)?;
    }
    Ok(())
}
