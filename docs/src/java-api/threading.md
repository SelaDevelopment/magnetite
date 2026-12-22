# Threading model for Java plugins

> **Partly planned.** Threads, schedulers and lease lending work as described here. The plugin modes, @ParallelSafe and the ThreadingService are not available yet, and neither is the rest of [magnetite-api](overview.md).

Magnetite ticks each world in parallel with the Lattice engine, yet Java plugins still see one main thread. This page says where your code runs and what it may touch.

## One tick, eight phases

| Phase | TickPhase | Runs on | Plugin code here |
|---|---|---|---|
| P0 Ingest | INGEST | Server thread, serial | join, quit and chunk events |
| P1 Global | GLOBAL | Server thread, serial | chat events |
| P2 Players | PLAYERS | tile workers, 4 colors | player events |
| P3 World | WORLD | tile workers, 4 colors | block events |
| P4 Entities | ENTITIES | tile workers, 4 colors | entity events |
| P5 Commit | COMMIT | Server thread, serial | events of vehicles, portals, raids and the other worlds. Queued writes apply here |
| P6 Main window | MAIN_WINDOW | Server thread | commands, sync tasks, callSyncMethod and the tasks of every tick scheduler |
| P7 Publish | PUBLISH | parallel, read-only | none |

The third column names the thread of the engine. Java listeners always run on the Server thread, also for events of tile workers.

- P2 to P4 run as 4 checkerboard color sub-steps. All active tiles of one color tick at once.
- There is one global tick at 20 TPS. Tiles never drift apart in time.

## The Server thread

- One JVM thread named "Server thread" runs all Java plugin code except async tasks: listeners, sync tasks, commands and service calls.
- Bukkit.isPrimaryThread() is true only there, so thread checks and ThreadLocals behave as on Paper.
- No Rust lock is held while it runs Java.
- Plugin to plugin calls, such as a chat plugin calling an economy plugin and a permission plugin, are plain Java calls on this one thread.

## Lease lending

How an event fired inside a tile reaches a listener:

1. The worker checks a per-event-kind flag byte. With no listener, the event is never built.
2. Otherwise it queues the event for the Server thread and blocks.
3. The Server thread borrows the worker's lease and runs all listeners in priority order. Cancellation stays synchronous.
4. The worker resumes with the result.

Hot events such as PlayerMoveEvent are batched per tile in P2: one handoff per tile, not per player.

## Reads and writes outside your lease

| Target | Read | Write |
|---|---|---|
| The entity the event is about | live | live |
| Anything else during an event of a tile | live, outside the lease the other tiles stop for a moment | queued and applied in P5, in submission order |

- The read-your-writes overlay makes this work as expected:

```java
player.teleport(farAway);
player.getLocation(); // returns farAway before P5 applies the move
```

- spawn returns an embryo entity. Its id is already reserved, and setters called on it apply before it appears.
- In P6 the whole world is paused, so every read and write there is live.

## Plugin modes

Planned. Today every plugin works like LEGACY. A plugin that declares folia-supported loads, but its code runs on the Server thread too.

| PluginMode | Declared by | Behavior |
|---|---|---|
| LEGACY | default | Everything on the Server thread |
| REGION_THREADED | folia-supported: true | Runs on tile workers |
| PARALLEL_SAFE | magnetite.parallel-safe: true | Runs on tile workers |

- Plugins that declare folia-supported are compatibility tier B.
- A call from parallel code into a legacy plugin will run on the Server thread.

## @ParallelSafe on listeners

Planned. Overrides the plugin mode for one listener class or one handler method. Method beats class beats plugin.

```java
public final class VoidGuard implements Listener {

    // A legacy plugin can move one hot handler off the Server thread.
    @ParallelSafe
    @EventHandler(ignoreCancelled = true)
    public void onMove(PlayerMoveEvent event) {
        if (event.getTo().getY() < -128) {
            event.setCancelled(true);
        }
    }

    // A parallel plugin can pin one handler to the Server thread.
    @ParallelSafe(false)
    @EventHandler
    public void onJoin(PlayerJoinEvent event) {
        LegacyEconomy.load(event.getPlayer());
    }
}
```

## Rules for parallel code

These matter once plugin modes exist. Async tasks have to follow the rules about threads and blocking today.

- Touch only what your lease covers. Check with TileService.owns or Bukkit.isOwnedByCurrentRegion.
- Expect many threads at once. Your own collections must be concurrent.
- Never block. No locks held across Bukkit calls, no joins on futures, no sleeps.
- Do not keep a Lease past the call that obtained it.
- Move work elsewhere through the region schedulers.

## Schedulers

| API | Runs in | Thread |
|---|---|---|
| BukkitScheduler runTask, runTaskLater, runTaskTimer | P6 | Server thread |
| BukkitScheduler async tasks | any time | async pool |
| callSyncMethod | completes in P6 | Server thread |
| GlobalRegionScheduler, RegionScheduler | P6, after Bukkit tasks | Server thread |
| EntityScheduler | P6, after region tasks | Server thread |
| AsyncScheduler | any time | async pool |

```java
Bukkit.getRegionScheduler().execute(plugin, location,
        () -> location.getBlock().setType(Material.STONE));
player.getScheduler().run(plugin, task -> player.setFireTicks(0), null);
Bukkit.getGlobalRegionScheduler().execute(plugin, () -> world.setStorm(false));
Bukkit.getAsyncScheduler().runNow(plugin, task -> saveStats());
```

Futures given to the Server thread, such as teleportAsync and getChunkAtAsync, never wait on a barrier.

## Introspection

Planned.

```java
ThreadingService threading = Magnetite.server().threading();

ExecutionContext context = threading.context();
Optional<TickPhase> phase = threading.currentPhase();
Optional<Lease> lease = threading.currentLease();

lease.ifPresent(l -> plugin.getLogger().info(context + " in " + l.phase().label()
        + " owns chunks " + l.minChunkX() + " to " + l.maxChunkX()
        + (l.isLent() ? ", lent to the Server thread" : "")));
```

| ExecutionContext | Meaning |
|---|---|
| SERVER_THREAD | Server thread outside P6, often on a lent lease |
| TILE_WORKER | Lattice worker under a tile lease |
| GLOBAL_PHASE | P1 |
| MAIN_WINDOW | Server thread in P6 |
| ASYNC | async pool |
| NETWORK | network threads, where packet listeners run |
| OTHER | threads Magnetite did not create |
