# Threading model for Java plugins

Magnetite ticks each world in parallel with the Lattice engine, yet legacy plugins still see one main thread. This page says where your code runs and what it may touch.

## One tick, eight phases

| Phase | TickPhase | Runs on | Plugin code here |
|---|---|---|---|
| P0 Ingest | INGEST | coordinator, serial | none |
| P1 Global | GLOBAL | coordinator, serial | Global region scheduler tasks |
| P2 Players | PLAYERS | tile workers, 4 colors | player events |
| P3 World | WORLD | tile workers, 4 colors | block events, region tasks, Tile.execute |
| P4 Entities | ENTITIES | tile workers, 4 colors | entity events, entity tasks |
| P5 Commit | COMMIT | native, whole-world lease | none. Deferred writes and block batches apply here |
| P6 Main window | MAIN_WINDOW | Server thread | legacy sync tasks, callSyncMethod |
| P7 Publish | PUBLISH | parallel, read-only | none. Snapshot captures happen here |

- P2 to P4 run as 4 checkerboard color sub-steps. All active tiles of one color tick at once.
- There is one global tick at 20 TPS. Tiles never drift apart in time.

## The Server thread

- One JVM thread named "Server thread" runs all legacy plugin code: listeners, sync tasks, commands and service calls.
- Bukkit.isPrimaryThread() is true only there, so thread checks and ThreadLocals behave as on Paper.
- It never waits on a worker or a barrier, and no Rust lock is held while it runs Java.
- Plugin to plugin calls, such as a chat plugin calling an economy plugin and a permission plugin, are plain Java calls on this one thread.

## Lease lending

How an event fired inside a tile reaches a legacy listener:

1. The worker checks a per-event-kind flag byte. With no listener, the event is never built.
2. Otherwise it queues the event for the Server thread and blocks.
3. The Server thread borrows the worker's lease and runs all listeners in priority order. Cancellation stays synchronous.
4. The worker resumes with the result.

Hot events such as PlayerMoveEvent are batched per tile in P2: one handoff per tile, not per player.

## Reads and writes outside your lease

| Target | Read | Write |
|---|---|---|
| Inside the current lease | live | live |
| Outside it | published state plus your own pending writes | deferred to P5, applied in submission order |

- The read-your-writes overlay makes this work as expected:

```java
player.teleport(farAway);
player.getLocation(); // returns farAway before P5 applies the move
```

- spawn returns an embryo entity. Its id is already reserved, and setters called on it apply before it appears.
- In P6 the whole world is paused, so every read and write there is live.

## Plugin modes

| PluginMode | Declared by | Behavior |
|---|---|---|
| LEGACY | default | Everything on the Server thread |
| REGION_THREADED | folia-supported: true | Runs on tile workers |
| PARALLEL_SAFE | magnetite.parallel-safe: true | Runs on tile workers |

- Plugins that declare folia-supported are compatibility tier B.
- When parallel code calls into a legacy plugin, Magnetite rewrites that call site at class load to route it to the Server thread.

## @ParallelSafe on listeners

Overrides the plugin mode for one listener class or one handler method. Method beats class beats plugin.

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
| RegionScheduler | P3 of the owning tile | tile worker, or Server thread for legacy plugins |
| EntityScheduler | P4, following the entity | tile worker, or Server thread for legacy plugins |
| GlobalRegionScheduler | P1 | global phase |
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
