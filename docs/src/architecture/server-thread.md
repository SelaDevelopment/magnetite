# The Server thread

A dedicated JVM-attached thread named **Server thread** runs all legacy plugin code: listeners, sync tasks, commands and service calls.

- Thread identity, ThreadLocals and Bukkit.isPrimaryThread behave as on Paper.
- Plugin to plugin calls, such as a chat plugin calling an economy plugin and a permission plugin, are plain Java calls on one thread.
- It owns P6, the main window, and serves lent leases during P2 to P4.

## Lease lending

How a worker fires an event that a legacy plugin listens to:

1. **Check flags.** The worker reads the flag byte for the event kind. If nothing listens, the event is never built.
2. **Write the payload.** The worker writes the event into its arena.
3. **Queue a request.** It queues Req with the event kind, the payload offset and its lease for the Server thread.
4. **Wait.** It spins briefly, then waits on an address: futex on Linux, WaitOnAddress on Windows.
5. **Borrow.** The Server thread takes the request and borrows the blocked worker's lease.
6. **Dispatch.** It runs every listener in priority order: Rust listeners first, then Java listeners, at each priority.
7. **Return.** It writes the result back, gives the lease back and wakes the worker.

Cancellable events stay synchronous: the worker sees the final cancelled flag before it continues.

### Event flags

| Flag | Meaning |
|---|---|
| HAS_ANY | At least one listener. Without it the event is skipped entirely. |
| HAS_LEGACY | A listener needs the Server thread, so lending is required |
| NEEDS_RESULT | A listener may change the outcome, so the result is read back |

### Batching

Hot events such as PlayerMoveEvent are batched per tile in P2. One handoff carries all moves of a tile.

## Reads and writes from plugin code

| Where | Reads | Writes |
|---|---|---|
| Inside the lent lease | Live | Immediate |
| Outside the lease | Published state plus the plugin's own pending writes | Deferred to P5, applied in submission order |
| P6 main window | Live everywhere | Immediate everywhere |

- The **read-your-writes overlay** keeps one tick of pending writes per plugin. teleport followed by getLocation returns the destination.
- spawn returns an **embryo** entity. Its id is reserved at once, and setters called on it apply before it appears.

## Scheduler mapping

| API | Runs |
|---|---|
| runTask, runTaskLater, runTaskTimer | P6 on the Server thread |
| runTaskAsynchronously and friends | Async pool |
| callSyncMethod | Completes in P6 |
| Region scheduler | P3, in the owning tile |
| Entity scheduler | P4, following the entity |
| Global region scheduler | P1 |
| Async scheduler | Async pool |

Futures handed to the Server thread, such as teleportAsync and getChunkAtAsync, never wait on a barrier.

## Deadlock rules

1. The Server thread never waits on a worker or a barrier.
2. No Rust lock is held across a call into Java. Debug builds assert this.
3. Plugin to plugin calls stay on one thread.
4. A barrier only completes once the Server thread's queue is empty.
5. A watchdog dumps Java and Rust stacks and names the plugins involved.

## Budget

Every legacy handler runs on one thread, so its cost adds up per tick. The tick budget at 20 TPS is 50 ms, and legacy handlers plus sync tasks must stay well inside it.

- Paper pays the same handler cost. Here the simulation runs in parallel elsewhere.
- More than 30 ms of Server thread time per tick means the concurrency tiers need redesigning first.
- Idea, not built: run tile slots as coroutines so a worker switches to another tile while it waits on the Server thread.

## Parallel-safe plugins

Plugins that declare folia-supported or Magnetite parallel-safe skip the handoff and run on workers. When such a plugin calls into legacy plugin code, LegacyGate routes that call to the Server thread. See [Threading rules](../plugins/threading-rules.md).
