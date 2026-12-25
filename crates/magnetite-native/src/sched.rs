use magnetite_api::Result;
use magnetite_api::entity::EntityId;
use magnetite_api::plugin::PluginId;
use magnetite_api::scheduler::{
    Delay, RetiredFn, SchedulerBackend, TaskContext, TaskFn, TaskHandle, TaskSpec, TaskStatus,
    TaskTarget,
};
use magnetite_api::server::Server;
use magnetite_api::tick::{ExecutionContext, Phase};
use magnetite_api::tile::{TileGeometry, TileId};
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

/// Which phase hook runs a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Global tasks.
    Global,
    /// Tile tasks.
    World,
    /// Entity tasks.
    Entities,
    /// Main window tasks on the Server thread.
    MainWindow,
}

// Longer delays end the same way.
const LONGEST: Duration = Duration::from_secs(u32::MAX as u64);

// Entities that just joined show up a tick later.
const JOIN_TICKS: u64 = 2;
const JOIN_TIME: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
enum Due {
    Tick(u64),
    At(Instant),
}

struct Task {
    handle: TaskHandle,
    target: TaskTarget,
    due: Due,
    period: Option<Delay>,
    run: Arc<Mutex<TaskFn>>,
    retired: Arc<Mutex<Option<RetiredFn>>>,
}

type Job = Box<dyn FnOnce() + Send>;

/// Task queues for the tick phases plus an async pool.
pub struct Scheduler {
    tick: Arc<AtomicU64>,
    geometry: TileGeometry,
    next: AtomicU64,
    tasks: Mutex<Vec<Task>>,
    // Tile and entity tasks.
    local: Mutex<Vec<Task>>,
    local_count: std::sync::atomic::AtomicUsize,
    // The async pool starts with the first async task.
    jobs: OnceLock<Mutex<mpsc::Sender<Job>>>,
    me: Weak<Scheduler>,
    server: OnceLock<Weak<dyn Server>>,
    stop: AtomicBool,
    timing: Arc<crate::timing::Timing>,
}

impl Scheduler {
    pub(crate) fn new(
        tick: Arc<AtomicU64>,
        geometry: TileGeometry,
        timing: Arc<crate::timing::Timing>,
    ) -> Arc<Self> {
        Arc::new_cyclic(|me| Self {
            tick,
            geometry,
            next: AtomicU64::new(1),
            tasks: Mutex::new(Vec::new()),
            local: Mutex::new(Vec::new()),
            local_count: std::sync::atomic::AtomicUsize::new(0),
            jobs: OnceLock::new(),
            me: me.clone(),
            server: OnceLock::new(),
            stop: AtomicBool::new(false),
            timing,
        })
    }

    // Starts the async workers and the thread that looks for due tasks.
    fn start_async(&self) -> Mutex<mpsc::Sender<Job>> {
        let (tx, rx) = mpsc::channel::<Job>();
        let rx = Arc::new(Mutex::new(rx));
        for i in 0..2 {
            let rx = rx.clone();
            std::thread::Builder::new()
                .name(format!("magnetite-plugin-async-{i}"))
                .spawn(move || {
                    // The guard must drop before the job runs.
                    let next = || rx.lock().recv();
                    while let Ok(job) = next() {
                        job();
                    }
                })
                .expect("the OS refused to start a plugin async worker thread");
        }
        let weak = self.me.clone();
        std::thread::Builder::new()
            .name("magnetite-plugin-timer".into())
            .spawn(move || {
                while let Some(s) = weak.upgrade() {
                    if s.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    s.run_async_due();
                    drop(s);
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
            .expect("the OS refused to start the plugin timer thread");
        Mutex::new(tx)
    }

    pub(crate) fn set_server(&self, server: Weak<dyn Server>) {
        let _ = self.server.set(server);
    }

    pub(crate) fn shutdown(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn due_of(&self, delay: Delay) -> Due {
        match delay {
            Delay::Ticks(t) => Due::Tick(self.tick.load(Ordering::Relaxed).saturating_add(t.get())),
            Delay::Wall(d) => Due::At(Instant::now() + d.min(LONGEST)),
        }
    }

    fn is_due(&self, due: Due, tick: u64) -> bool {
        match due {
            Due::Tick(t) => tick >= t,
            Due::At(at) => Instant::now() >= at,
        }
    }

    // Tells whether a task should have run by now.
    fn is_overdue(&self, due: Due, tick: u64) -> bool {
        match due {
            Due::Tick(t) => tick >= t.saturating_add(JOIN_TICKS),
            Due::At(at) => Instant::now() >= at + JOIN_TIME,
        }
    }

    /// Scheduled tasks of a plugin.
    pub fn count(&self, plugin: PluginId) -> u32 {
        let live = |t: &&Task| t.handle.plugin() == plugin && !t.handle.status().is_done();
        let queued = self.tasks.lock().iter().filter(live).count();
        (queued + self.local.lock().iter().filter(live).count()) as u32
    }

    /// Cancels every task of a plugin and runs the retired callbacks.
    pub fn retire_plugin(&self, plugin: PluginId) {
        let mut gone: Vec<Task> = {
            let mut tasks = self.tasks.lock();
            let (gone, keep) = tasks.drain(..).partition(|t| t.handle.plugin() == plugin);
            *tasks = keep;
            gone
        };
        {
            let mut local = self.local.lock();
            let (mine, keep): (Vec<Task>, Vec<Task>) =
                local.drain(..).partition(|t| t.handle.plugin() == plugin);
            self.local_count.store(keep.len(), Ordering::Relaxed);
            *local = keep;
            gone.extend(mine);
        }
        for t in gone {
            retire(&t);
        }
    }

    /// True when tile or entity tasks wait.
    pub fn has_local_tasks(&self) -> bool {
        self.local_count.load(Ordering::Relaxed) > 0
    }

    /// Runs the due tile tasks of one tile.
    pub fn run_lease_stage(
        &self,
        stage: Stage,
        tile: TileId,
        owns_entity: &dyn Fn(u32) -> bool,
        server: &dyn Server,
    ) {
        if !self.has_local_tasks() {
            return;
        }
        let tick = self.tick.load(Ordering::Relaxed);
        let due: Vec<Task> = {
            let mut local = self.local.lock();
            let mut out = Vec::new();
            let mut i = 0;
            while i < local.len() {
                let t = &local[i];
                let mine = match (stage, t.target) {
                    (Stage::World, TaskTarget::Tile { world, chunk }) => {
                        world == tile.world && self.geometry.tile_of_chunk(chunk) == tile.pos
                    }
                    (Stage::Entities, TaskTarget::Entity(id)) => owns_entity(id.raw()),
                    _ => false,
                };
                if t.handle.status().is_done() || (mine && self.is_due(t.due, tick)) {
                    out.push(local.swap_remove(i));
                    self.local_count.fetch_sub(1, Ordering::Relaxed);
                } else {
                    i += 1;
                }
            }
            out
        };
        for mut t in due {
            if t.handle.status().is_done() {
                retire(&t);
                continue;
            }
            let phase = match t.target {
                TaskTarget::Tile { .. } => Phase::World,
                TaskTarget::Entity(_) => Phase::Entities,
                _ => continue,
            };
            let exec = ExecutionContext::Tile {
                tile,
                phase,
                lent: false,
            };
            self.execute(&mut t, server, tick, exec);
        }
    }

    fn stage_of(target: TaskTarget) -> Option<Stage> {
        match target {
            TaskTarget::Global => Some(Stage::Global),
            TaskTarget::Tile { .. } | TaskTarget::Entity(_) => None,
            TaskTarget::MainWindow => Some(Stage::MainWindow),
            TaskTarget::Async => None,
        }
    }

    fn context(&self, server: &dyn Server, target: TaskTarget) -> Option<ExecutionContext> {
        Some(match target {
            TaskTarget::Global => ExecutionContext::Global,
            TaskTarget::MainWindow => ExecutionContext::MainWindow,
            TaskTarget::Async => ExecutionContext::Async,
            TaskTarget::Tile { world, chunk } => ExecutionContext::Tile {
                tile: TileId::new(world, self.geometry.tile_of_chunk(chunk)),
                phase: Phase::World,
                lent: false,
            },
            TaskTarget::Entity(id) => {
                // A task for an entity that is gone is retired.
                let entity = server.entity(id)?;
                let tile = server.tiles().tile_of_entity(&entity)?;
                ExecutionContext::Tile {
                    tile,
                    phase: Phase::Entities,
                    lent: false,
                }
            }
        })
    }

    // Retires the due tasks of entities that left the world.
    fn retire_gone(&self, server: &dyn Server, tick: u64) {
        if !self.has_local_tasks() {
            return;
        }
        let mut waiting: Vec<EntityId> = Vec::new();
        for t in self.local.lock().iter() {
            if let TaskTarget::Entity(id) = t.target
                && self.is_overdue(t.due, tick)
            {
                waiting.push(id);
            }
        }
        waiting.retain(|&id| server.entity(id).is_none());
        if waiting.is_empty() {
            return;
        }
        let gone: Vec<Task> = {
            let mut local = self.local.lock();
            let (gone, keep): (Vec<Task>, Vec<Task>) = local.drain(..).partition(|t| {
                matches!(t.target, TaskTarget::Entity(id)
                    if waiting.contains(&id) && self.is_overdue(t.due, tick))
            });
            self.local_count.store(keep.len(), Ordering::Relaxed);
            *local = keep;
            gone
        };
        for t in gone {
            t.handle.transition(TaskStatus::Retired);
            retire(&t);
        }
    }

    /// Runs the tasks that are due for a stage. Called from the phase hooks of the tick.
    pub fn run_stage(&self, stage: Stage, server: &dyn Server) {
        let tick = self.tick.load(Ordering::Relaxed);
        if stage == Stage::MainWindow {
            self.retire_gone(server, tick);
        }
        let due: Vec<Task> = {
            let mut tasks = self.tasks.lock();
            let mut out = Vec::new();
            let mut i = 0;
            while i < tasks.len() {
                let t = &tasks[i];
                if t.handle.is_cancelled() || t.handle.status().is_done() {
                    out.push(tasks.swap_remove(i));
                    continue;
                }
                if Self::stage_of(t.target) == Some(stage) && self.is_due(t.due, tick) {
                    out.push(tasks.swap_remove(i));
                    continue;
                }
                i += 1;
            }
            out
        };
        for mut t in due {
            if t.handle.status().is_done() {
                retire(&t);
                continue;
            }
            let Some(exec) = self.context(server, t.target) else {
                t.handle.cancel();
                retire(&t);
                continue;
            };
            self.execute(&mut t, server, tick, exec);
        }
    }

    fn execute(&self, t: &mut Task, server: &dyn Server, tick: u64, exec: ExecutionContext) {
        if !t.handle.transition(TaskStatus::Running) {
            return;
        }
        let cx = TaskContext::new(server, &t.handle, tick, exec);
        let result = {
            let mut f = t.run.lock();
            let plugin = t.handle.plugin();
            self.timing.measure(plugin, exec, || (f)(&cx))
        };
        if let Err(panic) = result {
            tracing::error!("a plugin task panicked and was cancelled: {panic}");
            t.handle.cancel();
        }
        match t.period {
            Some(p) if !t.handle.status().is_done() => {
                t.due = self.due_of(p);
                // Back to scheduled for the next run. A task cancelled while running stays cancelled.
                t.handle.transition(TaskStatus::Scheduled);
                let again = Task {
                    handle: t.handle.clone(),
                    target: t.target,
                    due: t.due,
                    period: t.period,
                    run: t.run.clone(),
                    retired: t.retired.clone(),
                };
                self.push(again);
            }
            _ => {
                t.handle.transition(TaskStatus::Finished);
            }
        }
    }

    fn push(&self, task: Task) {
        if matches!(task.target, TaskTarget::Tile { .. } | TaskTarget::Entity(_)) {
            self.local.lock().push(task);
            self.local_count.fetch_add(1, Ordering::Relaxed);
        } else {
            self.tasks.lock().push(task);
        }
    }

    fn run_async_due(self: &Arc<Self>) {
        let Some(server) = self.server.get().and_then(Weak::upgrade) else {
            return;
        };
        let tick = self.tick.load(Ordering::Relaxed);
        let due: Vec<Task> = {
            let mut tasks = self.tasks.lock();
            let mut out = Vec::new();
            let mut i = 0;
            while i < tasks.len() {
                let t = &tasks[i];
                let take = t.handle.status().is_done()
                    || (t.target == TaskTarget::Async && self.is_due(t.due, tick));
                if take {
                    out.push(tasks.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            out
        };
        for mut t in due {
            if t.handle.status().is_done() {
                retire(&t);
                continue;
            }
            let sched = self.clone();
            let server = server.clone();
            let jobs = self.jobs.get_or_init(|| self.start_async());
            let _ = jobs.lock().send(Box::new(move || {
                let tick = sched.tick.load(Ordering::Relaxed);
                sched.execute(&mut t, &*server, tick, ExecutionContext::Async);
            }));
        }
    }
}

fn retire(t: &Task) {
    let call = t.retired.lock().take();
    if let Some(Err(panic)) = call.map(|f| f()) {
        tracing::error!("a plugin panicked in the retired callback of a task: {panic}");
    }
}

impl SchedulerBackend for Scheduler {
    fn submit(&self, spec: TaskSpec) -> Result<TaskHandle> {
        if spec.target == TaskTarget::Async {
            self.jobs.get_or_init(|| self.start_async());
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let handle = TaskHandle::new(id, spec.plugin);
        self.push(Task {
            handle: handle.clone(),
            target: spec.target,
            due: self.due_of(spec.delay),
            period: spec.period,
            run: Arc::new(Mutex::new(spec.task)),
            retired: Arc::new(Mutex::new(spec.retired)),
        });
        Ok(handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Empty;
    use std::sync::atomic::AtomicU32;

    #[test]
    fn the_async_pool_starts_with_its_first_task() {
        let timing = Arc::new(crate::timing::Timing::default());
        let sched = Scheduler::new(Arc::default(), TileGeometry::default(), timing);
        let server: Arc<dyn Server> = Arc::new(Empty);
        sched.set_server(Arc::downgrade(&server));
        assert!(sched.jobs.get().is_none());
        let (tx, rx) = mpsc::channel();
        let tasks = magnetite_api::scheduler::AsyncScheduler::new(sched, PluginId::from_raw(1));
        for n in 0..2 {
            let tx = tx.clone();
            let run = move |_: &TaskContext<'_>| tx.send(n).expect("the test waits");
            tasks.run_now(run).expect("a task");
        }
        let wait = Duration::from_secs(20);
        let got = [(); 2].map(|()| rx.recv_timeout(wait).expect("both run"));
        assert_eq!(got.iter().sum::<i32>(), 1);
    }

    #[test]
    fn a_delay_of_any_length_only_waits() {
        let tick = Arc::new(AtomicU64::new(5));
        let timing = Arc::new(crate::timing::Timing::default());
        let sched = Scheduler::new(tick, TileGeometry::default(), timing);
        let ticks = |n| Delay::Ticks(magnetite_api::scheduler::Ticks::new(n));
        for delay in [Delay::Wall(Duration::MAX), ticks(u64::MAX)] {
            let due = sched.due_of(delay);
            assert!(!sched.is_due(due, 100));
            assert!(!sched.is_overdue(due, 100));
        }
        assert!(sched.is_due(sched.due_of(ticks(1)), 6));
    }

    #[test]
    fn tasks_of_entities_that_left_retire() {
        let tick = Arc::new(AtomicU64::new(0));
        let timing = Arc::new(crate::timing::Timing::default());
        let sched = Scheduler::new(tick.clone(), TileGeometry::default(), timing);
        let ended = Arc::new(AtomicU32::new(0));
        let counter = ended.clone();
        let handle = TaskHandle::new(1, PluginId::from_raw(1));
        sched.push(Task {
            handle: handle.clone(),
            target: TaskTarget::Entity(EntityId::from_raw(7)),
            due: Due::Tick(1),
            period: None,
            run: Arc::new(Mutex::new(Box::new(|_| unreachable!("the entity is gone")))),
            retired: Arc::new(Mutex::new(Some(Box::new(move || {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })))),
        });
        for now in 0..6 {
            tick.store(now, Ordering::Relaxed);
            sched.run_stage(Stage::MainWindow, &Empty);
            let expected = u32::from(now > JOIN_TICKS);
            assert_eq!(ended.load(Ordering::Relaxed), expected, "tick {now}");
        }
        assert_eq!(handle.status(), TaskStatus::Retired);
        assert!(!sched.has_local_tasks());
    }
}
