use std::fmt;
use std::ops::Add;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use crate::entity::{EntityHandle, EntityId};
use crate::error::{Error, Ran, Result};
use crate::guard::{Held, guard};
use crate::plugin::PluginId;
use crate::server::Server;
use crate::tick::{ExecutionContext, Phase};
use crate::world::{ChunkPos, WorldId};

/// A number of server ticks. There are 20 per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct Ticks(u64);

impl Ticks {
    /// No delay.
    pub const ZERO: Ticks = Ticks(0);
    /// One tick.
    pub const ONE: Ticks = Ticks(1);
    /// Ticks per second at full speed.
    pub const PER_SECOND: u64 = 20;

    /// A number of ticks.
    pub const fn new(ticks: u64) -> Self {
        Self(ticks)
    }

    /// Whole seconds as ticks.
    pub const fn from_seconds(seconds: u64) -> Self {
        Self(seconds * Self::PER_SECOND)
    }

    /// A duration as ticks.
    pub fn from_duration(duration: Duration) -> Self {
        Self(duration.as_millis().div_ceil(50) as u64)
    }

    /// The raw count.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// Nominal duration at 20 ticks per second.
    pub const fn as_duration(self) -> Duration {
        Duration::from_millis(self.0 * 50)
    }
}

impl Add for Ticks {
    type Output = Ticks;
    fn add(self, rhs: Ticks) -> Ticks {
        Ticks(self.0 + rhs.0)
    }
}

impl fmt::Display for Ticks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ticks", self.0)
    }
}

/// Lifecycle state of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TaskStatus {
    /// Waiting for its next run.
    Scheduled = 0,
    /// Running now.
    Running = 1,
    /// Finished and will not run again.
    Finished = 2,
    /// Cancelled before finishing.
    Cancelled = 3,
    /// Its entity was removed.
    Retired = 4,
}

impl TaskStatus {
    fn from_u8(v: u8) -> Self {
        match v {
            0 => TaskStatus::Scheduled,
            1 => TaskStatus::Running,
            2 => TaskStatus::Finished,
            3 => TaskStatus::Cancelled,
            _ => TaskStatus::Retired,
        }
    }

    /// True once the task will never run again.
    pub const fn is_done(self) -> bool {
        matches!(
            self,
            TaskStatus::Finished | TaskStatus::Cancelled | TaskStatus::Retired
        )
    }
}

struct TaskInner {
    id: u64,
    plugin: PluginId,
    status: AtomicU8,
}

/// Shared handle to a scheduled task. Clones refer to the same task.
#[derive(Clone)]
pub struct TaskHandle(Arc<TaskInner>);

impl TaskHandle {
    /// Creates a handle in the scheduled state. Used by the server.
    pub fn new(id: u64, plugin: PluginId) -> Self {
        Self(Arc::new(TaskInner {
            id,
            plugin,
            status: AtomicU8::new(TaskStatus::Scheduled as u8),
        }))
    }

    /// Task id.
    pub fn id(&self) -> u64 {
        self.0.id
    }

    /// Owning plugin.
    pub fn plugin(&self) -> PluginId {
        self.0.plugin
    }

    /// Current state.
    pub fn status(&self) -> TaskStatus {
        TaskStatus::from_u8(self.0.status.load(Ordering::Acquire))
    }

    /// Cancels future runs and returns false if the task was already done. Safe from any thread.
    pub fn cancel(&self) -> bool {
        let mut current = self.0.status.load(Ordering::Acquire);
        loop {
            if TaskStatus::from_u8(current).is_done() {
                return false;
            }
            match self.0.status.compare_exchange_weak(
                current,
                TaskStatus::Cancelled as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
    }

    /// True if cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.status() == TaskStatus::Cancelled
    }

    /// Moves to a new state unless the task is already done. Used by the server.
    pub fn transition(&self, to: TaskStatus) -> bool {
        let mut current = self.0.status.load(Ordering::Acquire);
        loop {
            if TaskStatus::from_u8(current).is_done() {
                return false;
            }
            match self.0.status.compare_exchange_weak(
                current,
                to as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
    }
}

impl fmt::Debug for TaskHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TaskHandle({}, {:?})", self.id(), self.status())
    }
}

/// Context passed to every task run.
pub struct TaskContext<'a> {
    server: &'a dyn Server,
    handle: &'a TaskHandle,
    tick: u64,
    execution: ExecutionContext,
}

impl<'a> TaskContext<'a> {
    /// Creates a context. Used by the server.
    pub fn new(
        server: &'a dyn Server,
        handle: &'a TaskHandle,
        tick: u64,
        execution: ExecutionContext,
    ) -> Self {
        Self {
            server,
            handle,
            tick,
            execution,
        }
    }

    /// The server.
    pub fn server(&self) -> &'a dyn Server {
        self.server
    }

    /// This task. Cancel it to stop a repeating task.
    pub fn handle(&self) -> &'a TaskHandle {
        self.handle
    }

    /// Current tick.
    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// Where the task runs.
    pub fn execution(&self) -> ExecutionContext {
        self.execution
    }
}

/// Where a task runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaskTarget {
    /// Inside the tile that owns the chunk in P3.
    Tile {
        /// World that holds the chunk.
        world: WorldId,
        /// Chunk whose owning tile runs the task.
        chunk: ChunkPos,
    },
    /// Inside the tile the entity is homed in during P4.
    Entity(EntityId),
    /// In P1.
    Global,
    /// In P6 on the Server thread.
    MainWindow,
    /// On the async pool.
    Async,
}

impl TaskTarget {
    /// Phase the task runs in. None for async tasks.
    pub const fn phase(self) -> Option<Phase> {
        match self {
            TaskTarget::Tile { .. } => Some(Phase::World),
            TaskTarget::Entity(_) => Some(Phase::Entities),
            TaskTarget::Global => Some(Phase::Global),
            TaskTarget::MainWindow => Some(Phase::MainWindow),
            TaskTarget::Async => None,
        }
    }
}

/// A delay in ticks or in wall clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Delay {
    /// Server ticks.
    Ticks(Ticks),
    /// Wall clock time. Only for async tasks.
    Wall(Duration),
}

/// Type erased task body.
pub type TaskFn = Box<dyn FnMut(&TaskContext<'_>) -> Ran + Send>;

/// Callback run when a task's entity is removed before the task finishes.
pub type RetiredFn = Box<dyn FnOnce() -> Ran + Send>;

/// A task ready for the scheduler.
#[non_exhaustive]
pub struct TaskSpec {
    /// Owning plugin.
    pub plugin: PluginId,
    /// Where it runs.
    pub target: TaskTarget,
    /// Delay before the first run.
    pub delay: Delay,
    /// Interval between runs. None runs once.
    pub period: Option<Delay>,
    /// The body.
    pub task: TaskFn,
    /// Entity tasks only.
    pub retired: Option<RetiredFn>,
}

impl fmt::Debug for TaskSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskSpec")
            .field("plugin", &self.plugin)
            .field("target", &self.target)
            .field("delay", &self.delay)
            .field("period", &self.period)
            .finish_non_exhaustive()
    }
}

/// Task submission. Implemented by the server.
pub trait SchedulerBackend: Send + Sync {
    /// Schedules a task.
    fn submit(&self, spec: TaskSpec) -> Result<TaskHandle>;
}

fn once(task: impl FnOnce(&TaskContext<'_>) + Send + 'static) -> TaskFn {
    let mut slot = Held::new(task);
    Box::new(move |cx| {
        guard(|| {
            if let Some(task) = slot.take() {
                task(cx);
            }
        })
    })
}

fn repeated(task: impl FnMut(&TaskContext<'_>) + Send + 'static) -> TaskFn {
    let mut task = Held::new(task);
    Box::new(move |cx| guard(|| task.get_mut()(cx)))
}

fn on_retired(call: impl FnOnce() + Send + 'static) -> RetiredFn {
    let mut slot = Held::new(call);
    Box::new(move || {
        guard(|| {
            if let Some(call) = slot.take() {
                call();
            }
        })
    })
}

fn check_period(period: Ticks) -> Result<()> {
    if period.get() == 0 {
        return Err(Error::InvalidArgument(
            "period must be at least one tick".into(),
        ));
    }
    Ok(())
}

#[derive(Clone)]
struct Submitter {
    backend: Arc<dyn SchedulerBackend>,
    plugin: PluginId,
}

impl Submitter {
    fn submit(
        &self,
        target: TaskTarget,
        delay: Delay,
        period: Option<Delay>,
        task: TaskFn,
        retired: Option<RetiredFn>,
    ) -> Result<TaskHandle> {
        self.backend.submit(TaskSpec {
            plugin: self.plugin,
            target,
            delay,
            period,
            task,
            retired,
        })
    }
}

macro_rules! scheduler_debug {
    ($ty:ident) => {
        impl fmt::Debug for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($ty), "({:?})"), self.0.plugin)
            }
        }
    };
}

/// Runs tasks in P3 inside the tile owning a chunk.
#[derive(Clone)]
pub struct TileScheduler(Submitter);

impl TileScheduler {
    /// Creates a scheduler for a plugin.
    pub fn new(backend: Arc<dyn SchedulerBackend>, plugin: PluginId) -> Self {
        Self(Submitter { backend, plugin })
    }

    /// Runs once at the next P3.
    pub fn run(
        &self,
        world: WorldId,
        chunk: ChunkPos,
        task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
    ) -> Result<TaskHandle> {
        self.run_delayed(world, chunk, Ticks::ZERO, task)
    }

    /// Runs once after a delay. A zero delay behaves like run.
    pub fn run_delayed(
        &self,
        world: WorldId,
        chunk: ChunkPos,
        delay: Ticks,
        task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
    ) -> Result<TaskHandle> {
        self.0.submit(
            TaskTarget::Tile { world, chunk },
            Delay::Ticks(delay),
            None,
            once(task),
            None,
        )
    }

    /// Runs repeatedly until cancelled.
    pub fn run_at_fixed_rate(
        &self,
        world: WorldId,
        chunk: ChunkPos,
        initial_delay: Ticks,
        period: Ticks,
        task: impl FnMut(&TaskContext<'_>) + Send + 'static,
    ) -> Result<TaskHandle> {
        check_period(period)?;
        let target = TaskTarget::Tile { world, chunk };
        self.0.submit(
            target,
            Delay::Ticks(initial_delay),
            Some(Delay::Ticks(period)),
            repeated(task),
            None,
        )
    }
}

scheduler_debug!(TileScheduler);

/// Runs tasks in P4 in the tile of an entity.
#[derive(Clone)]
pub struct EntityScheduler(Submitter);

impl EntityScheduler {
    /// Creates a scheduler for a plugin.
    pub fn new(backend: Arc<dyn SchedulerBackend>, plugin: PluginId) -> Self {
        Self(Submitter { backend, plugin })
    }

    /// Runs once at the next P4.
    pub fn run(
        &self,
        entity: &EntityHandle,
        task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
        retired: impl FnOnce() + Send + 'static,
    ) -> Result<TaskHandle> {
        self.run_delayed(entity, Ticks::ZERO, task, retired)
    }

    /// Runs once after a delay.
    pub fn run_delayed(
        &self,
        entity: &EntityHandle,
        delay: Ticks,
        task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
        retired: impl FnOnce() + Send + 'static,
    ) -> Result<TaskHandle> {
        if !entity.is_valid() {
            return Err(Error::EntityGone(entity.id()));
        }
        let target = TaskTarget::Entity(entity.id());
        self.0.submit(
            target,
            Delay::Ticks(delay),
            None,
            once(task),
            Some(on_retired(retired)),
        )
    }

    /// Runs repeatedly until cancelled or the entity is removed.
    pub fn run_at_fixed_rate(
        &self,
        entity: &EntityHandle,
        initial_delay: Ticks,
        period: Ticks,
        task: impl FnMut(&TaskContext<'_>) + Send + 'static,
        retired: impl FnOnce() + Send + 'static,
    ) -> Result<TaskHandle> {
        check_period(period)?;
        if !entity.is_valid() {
            return Err(Error::EntityGone(entity.id()));
        }
        let target = TaskTarget::Entity(entity.id());
        let period = Some(Delay::Ticks(period));
        self.0.submit(
            target,
            Delay::Ticks(initial_delay),
            period,
            repeated(task),
            Some(on_retired(retired)),
        )
    }
}

scheduler_debug!(EntityScheduler);

macro_rules! tick_scheduler {
    ($(#[$doc:meta])* $ty:ident, $target:expr) => {
        $(#[$doc])*
        #[derive(Clone)]
        pub struct $ty(Submitter);

        impl $ty {
            /// Creates a scheduler for a plugin.
            pub fn new(backend: Arc<dyn SchedulerBackend>, plugin: PluginId) -> Self {
                Self(Submitter { backend, plugin })
            }

            /// Runs once at the next occurrence of the phase.
            pub fn run(&self, task: impl FnOnce(&TaskContext<'_>) + Send + 'static) -> Result<TaskHandle> {
                self.run_delayed(Ticks::ZERO, task)
            }

            /// Runs once after a delay.
            pub fn run_delayed(
                &self,
                delay: Ticks,
                task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
            ) -> Result<TaskHandle> {
                self.0.submit($target, Delay::Ticks(delay), None, once(task), None)
            }

            /// Runs repeatedly until cancelled.
            pub fn run_at_fixed_rate(
                &self,
                initial_delay: Ticks,
                period: Ticks,
                task: impl FnMut(&TaskContext<'_>) + Send + 'static,
            ) -> Result<TaskHandle> {
                check_period(period)?;
                self.0.submit($target, Delay::Ticks(initial_delay), Some(Delay::Ticks(period)), repeated(task), None)
            }
        }

        scheduler_debug!($ty);
    };
}

tick_scheduler!(
    /// Runs tasks in P1. Only world level state is live.
    GlobalScheduler,
    TaskTarget::Global
);

tick_scheduler!(
    /// Runs tasks in P6 on the Server thread while paused.
    MainWindowScheduler,
    TaskTarget::MainWindow
);

/// Runs tasks on the async pool. Writes are deferred to P5.
#[derive(Clone)]
pub struct AsyncScheduler(Submitter);

impl AsyncScheduler {
    /// Creates a scheduler for a plugin.
    pub fn new(backend: Arc<dyn SchedulerBackend>, plugin: PluginId) -> Self {
        Self(Submitter { backend, plugin })
    }

    /// Runs as soon as a pool thread is free.
    pub fn run_now(
        &self,
        task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
    ) -> Result<TaskHandle> {
        self.run_delayed(Duration::ZERO, task)
    }

    /// Runs once after a wall clock delay.
    pub fn run_delayed(
        &self,
        delay: Duration,
        task: impl FnOnce(&TaskContext<'_>) + Send + 'static,
    ) -> Result<TaskHandle> {
        self.0.submit(
            TaskTarget::Async,
            Delay::Wall(delay),
            None,
            once(task),
            None,
        )
    }

    /// Runs repeatedly at a wall clock rate until cancelled.
    pub fn run_at_fixed_rate(
        &self,
        initial_delay: Duration,
        period: Duration,
        task: impl FnMut(&TaskContext<'_>) + Send + 'static,
    ) -> Result<TaskHandle> {
        if period.is_zero() {
            return Err(Error::InvalidArgument("period must be positive".into()));
        }
        self.0.submit(
            TaskTarget::Async,
            Delay::Wall(initial_delay),
            Some(Delay::Wall(period)),
            repeated(task),
            None,
        )
    }
}

scheduler_debug!(AsyncScheduler);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{NullServer, QueueBackend};

    #[test]
    fn ticks_convert() {
        assert_eq!(Ticks::from_seconds(3).get(), 60);
        assert_eq!(Ticks::from_duration(Duration::from_millis(51)).get(), 2);
        assert_eq!(Ticks::new(20).as_duration(), Duration::from_secs(1));
        assert_eq!((Ticks::ONE + Ticks::ONE).get(), 2);
    }

    #[test]
    fn cancel_is_idempotent() {
        let handle = TaskHandle::new(1, PluginId::from_raw(0));
        assert!(handle.cancel());
        assert!(!handle.cancel());
        assert!(handle.is_cancelled());
        assert!(!handle.transition(TaskStatus::Running));
    }

    #[test]
    fn one_shot_tasks_run_once() {
        let backend = Arc::new(QueueBackend::default());
        let global = GlobalScheduler::new(backend.clone(), PluginId::from_raw(3));
        let counter = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let c = counter.clone();
        global
            .run(move |_| {
                c.fetch_add(1, Ordering::SeqCst);
            })
            .unwrap();
        assert!(backend.run_all(&NullServer, 2).is_empty());
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        assert_eq!(backend.targets(), vec![TaskTarget::Global]);
    }

    #[test]
    fn zero_period_is_rejected() {
        let backend = Arc::new(QueueBackend::default());
        let main = MainWindowScheduler::new(backend.clone(), PluginId::from_raw(3));
        assert!(
            main.run_at_fixed_rate(Ticks::ZERO, Ticks::ZERO, |_| {})
                .is_err()
        );
        let pool = AsyncScheduler::new(backend, PluginId::from_raw(3));
        assert!(
            pool.run_at_fixed_rate(Duration::ZERO, Duration::ZERO, |_| {})
                .is_err()
        );
    }

    #[test]
    fn a_panic_of_a_task_is_handed_to_the_scheduler() {
        let backend = Arc::new(QueueBackend::default());
        let global = GlobalScheduler::new(backend.clone(), PluginId::from_raw(3));
        global.run(|_| panic!("once")).unwrap();
        global
            .run_at_fixed_rate(Ticks::ZERO, Ticks::ONE, |cx| panic!("tick {}", cx.tick()))
            .unwrap();
        assert_eq!(
            backend.run_all(&NullServer, 2),
            ["once", "tick 0", "tick 1"]
        );
        assert_eq!(
            on_retired(|| panic!("retired"))(),
            Err(crate::Panicked("retired".into()))
        );
    }
}
