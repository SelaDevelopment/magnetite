# Schedulers in Rust plugins

Each scheduler runs a task in a fixed part of the tick and on a known thread.

| Scheduler | Phase | Thread | Lease | Paper API equivalent |
|---|---|---|---|---|
| TileScheduler | P3 | Worker of the owning tile | That tile | RegionScheduler |
| EntityScheduler | P4 | Worker of the entity's tile | That tile, following the entity | EntityScheduler |
| GlobalScheduler | P1 | Coordinator | World-level state only | GlobalRegionScheduler |
| MainWindowScheduler | P6 | Server thread | Whole world | BukkitScheduler sync tasks |
| AsyncScheduler | None | Async pool | None | AsyncScheduler, async Bukkit tasks |

The async pool has two threads that start with the first async task.

Get them from PluginContext: tile_scheduler, entity_scheduler, global_scheduler, main_window_scheduler, async_scheduler. They are cheap to clone and safe to move into closures.

## Ticks

- Ticks is a count of server ticks, 20 per second.
- Ticks::from_seconds, Ticks::from_duration and as_duration convert.
- Tick schedulers take Ticks. AsyncScheduler takes Duration.

## Running tasks

Tick schedulers offer run, run_delayed and run_at_fixed_rate. AsyncScheduler offers run_now, run_delayed and run_at_fixed_rate. One-shot tasks take FnOnce. Repeating tasks take FnMut.

```rust
use magnetite_api::prelude::*;

fn start(ctx: &PluginContext, world: WorldId, player: &PlayerHandle) -> Result<()> {
    // Clear a block every second, inside the tile that owns it.
    let pos = BlockPos::new(0, 64, 0);
    ctx.tile_scheduler().run_at_fixed_rate(
        world,
        pos.chunk(),
        Ticks::ONE,
        Ticks::from_seconds(1),
        move |cx| {
            if let Some(w) = cx.server().world(world) {
                let _ = w.set_block(pos, BlockState::AIR);
            }
        },
    )?;

    // Heal the player in five seconds, wherever they are by then.
    let target = player.clone();
    ctx.entity_scheduler().run_delayed(
        &player.entity(),
        Ticks::from_seconds(5),
        move |_cx| {
            let _ = target.set_health(20.0);
        },
        || {},
    )?;

    // Announce once in the main window.
    ctx.main_window_scheduler().run(|cx| {
        cx.server().broadcast(&Component::text("Main window task ran"));
    })?;
    Ok(())
}
```

## Task handles

- Every call returns a TaskHandle. Clones share state.
- cancel stops future runs and returns false if the task was already done. A run in progress finishes.
- Inside a task, cx.handle().cancel() stops a repeating task.
- status reports Scheduled, Running, Finished, Cancelled or Retired.

## Entity tasks and retirement

- An entity task needs a retired callback. It runs instead of the task when the entity is removed first or the task is cancelled before it ran.
- Scheduling for an entity that is already gone fails with Error::EntityGone.

## Timing rules

- run waits for the next occurrence of the phase. If the phase already passed this tick, that is next tick.
- run_delayed with Ticks::ZERO behaves like run.
- A task of a tile that does not tick waits until the tile ticks.
- A period must be at least one tick. A zero period fails with Error::InvalidArgument.
- Never block a tile task waiting on work from a later phase. See [Threading rules](../plugins/threading-rules.md).
