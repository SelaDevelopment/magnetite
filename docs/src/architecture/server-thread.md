# The Server thread

The thread that drives the tick is also the **Server thread** of the JVM. It runs all Java plugin code except async tasks: listeners, sync tasks, commands and service calls.

- Thread identity, ThreadLocals and Bukkit.isPrimaryThread behave as on Paper.
- Plugin to plugin calls, such as a chat plugin calling an economy plugin and a permission plugin, are plain Java calls on one thread.
- It owns P6, the main window, and serves lent leases during P2 to P4.

## Lease lending

How a worker fires an event that a Java plugin listens to:

1. **Check flags.** The worker reads the flag byte for the event kind. If nothing listens, the event is never built.
2. **Write the payload.** The worker writes the event into a buffer.
3. **Queue a job.** It queues a job with the payload and a view of its lease for the Server thread.
4. **Wait.** It parks until the job is done.
5. **Borrow.** The Server thread takes the job and borrows the blocked worker's lease.
6. **Dispatch.** It runs every Java listener in priority order. Listeners of Rust plugins run before the Java ones, except for damage, where Java runs first.
7. **Return.** It keeps the result, gives the lease back and wakes the worker.

Cancellable events stay synchronous: the worker sees the final cancelled flag before it continues.

### Event flags

| Flag | Meaning |
|---|---|
| HAS_ANY | At least one listener. Without it the event is skipped entirely. |
| HAS_LEGACY | A listener belongs to a plugin without folia-supported. Nothing depends on it yet, every Java event is lent |
| NEEDS_RESULT | A listener may change the outcome, so the result is read back |

### Batching

Hot events such as PlayerMoveEvent are batched per tile in P2. One handoff carries all moves of a tile.

## Reads and writes from plugin code

| Where | Reads | Writes |
|---|---|---|
| The entity a lent event is about | Live | Immediate |
| Anything else during a lent event | Live. Outside the lease the other tiles stop for the read, for at most 100 ms | Queued and applied in P5, in submission order |
| P6 main window | Live everywhere | Immediate everywhere |

- The **read-your-writes overlay** holds queued teleports and block changes. teleport followed by getLocation returns the destination. All plugins share it, so one plugin sees the queued changes of another.
- spawn returns an **embryo** entity. Its id is reserved at once, and setters called on it apply before it appears.

## Scheduler mapping

| API | Runs |
|---|---|
| runTask, runTaskLater, runTaskTimer | P6 on the Server thread |
| runTaskAsynchronously and friends | Async pool |
| callSyncMethod | Completes in P6 |
| Tile.execute of the Magnetite API | Start of P3 on the Server thread, while no tile ticks |
| Global region scheduler, region scheduler | P6 on the Server thread, after Bukkit tasks |
| Entity scheduler | P6 on the Server thread, after region tasks |
| Async scheduler | Async pool |

The schedulers of Rust plugins run in their own phases. See [Rust schedulers](../rust-api/schedulers.md).

Futures handed to the Server thread, such as teleportAsync and getChunkAtAsync, never wait on a barrier.

## Deadlock rules

1. While a stage runs, the Server thread serves jobs instead of waiting. It waits for tiles only to pause them for a read, for at most 100 ms.
2. No Rust lock is held across a call into Java.
3. Plugin to plugin calls stay on one thread.
4. A barrier only completes once the Server thread's queue is empty.
5. A watchdog stops the server when a tick takes longer than max-tick-time and writes a crash report with the tick, tile and player counts.
6. A tick that fails or a chunk that cannot be generated ends the server too. It writes a crash report, stops the plugins and saves the worlds and players first. A plugin call that fails in Rust only answers as failed, and the server goes on.

## Budget

Every Java handler runs on one thread, so its cost adds up per tick. The tick budget at 20 TPS is 50 ms, and handlers plus sync tasks must stay well inside it.

- Paper pays the same handler cost. Here the simulation runs in parallel elsewhere.
- More than 30 ms of Server thread time per tick means the concurrency tiers need redesigning first.
- Idea, not built: run tile slots as coroutines so a worker switches to another tile while it waits on the Server thread.

## Parallel-safe plugins

Plugins that declare folia-supported load, and their region and entity scheduler tasks run. They get no worker threads yet: their listeners and tasks run on the Server thread like those of every other Java plugin. Only Rust plugins run on the workers. See [Threading rules](../plugins/threading-rules.md).
