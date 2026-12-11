# Tick phases

Every tick runs eight phases in order, for all worlds together. Target: 50 ms per tick.

```text
 tick N ──────────────────────────────────────────────────────────────────────►
 P0 Ingest     coordinator   ▇
 P1 Global     coordinator    ▇
 P2 Players    workers         C0│C1│C2│C3
 P3 World      workers                    C0│C1│C2│C3
 P4 Entities   workers                               C0│C1│C2│C3
 P5 Commit     coordinator                                        ▇
 P6 Main       Server thread                                       ▇▇
 P7 Publish    workers                                               ▇▇▇
                                    │ = barrier between color sub-steps
 Server thread: serves lent leases during P2 to P4, owns P6
```

## Summary

| Phase | Runs on | Parallel | Plugin code |
|---|---|---|---|
| P0 Ingest | Coordinator | No | None |
| P1 Global | Coordinator | No | Global scheduler tasks |
| P2 Players | Workers | Four color sub-steps | Player events, player commands |
| P3 World | Workers | Four color sub-steps | Tile scheduler tasks, block events |
| P4 Entities | Workers | Four color sub-steps | Entity scheduler tasks, entity events |
| P5 Commit | Coordinator | No | Events from escaped operations |
| P6 Main window | Server thread | No | Bukkit sync tasks, console commands, tick events |
| P7 Publish | Workers | Yes, read only | None |

## P0 Ingest

- Promote chunks that finished loading on the IO pool, nearest players first, in the spare time of the tick.
- Take joins and quits for about 8 ms each, so a crowd is spread over a few ticks.
- Rebuild the active tile set from the chunks that changed.
- Drain decoded input from network queues into per-tile queues.
- Release entities from limbo when their target chunk arrived.
- The only phase that changes the chunk map.

## P1 Global

- World time, weather, world border, raids.
- Global scheduler tasks, the global region scheduler.
- World-level state is live. Chunk and entity access uses published state and deferred writes.

## P2 Players

- Movement with validation, digging, placing, using items, commands.
- Hot events such as moves are batched per tile, so the Server thread gets one handoff per tile.
- Reach is far below the 32 block halo, so player actions never leave the lease.

## P3 World

- Scheduled block and fluid ticks, random ticks, mob spawning.
- Tile scheduler tasks, the region scheduler, run here in their owning tile.

## P4 Entities

- Entity AI, physics, block entities.
- Entity scheduler tasks follow their entity into whatever tile it is in.

## P5 Commit

- Holds a whole-world lease.
- Applies deferred plugin writes in submission order.
- Replays the escape queue: TNT cannon projectiles, huge explosions, long teleports.
- Migrates entities between worlds.
- Sends the removed entity slots to Java so stale wrappers are dropped.

## P6 Main window

- Runs on the Server thread while the whole world is paused. Everything is live and writable.
- Bukkit runTask, runTaskLater and runTaskTimer, callSyncMethod completions, console commands.
- ServerTickEvent fires at the start and end of the window.

## P7 Publish

- Read only, parallel.
- Entity tracking, chunk and entity packet building. Broadcast packets are encoded once and shared.
- Publishes the state that off-tile readers see during the next tick.

## Barriers

- A barrier separates every color sub-step and every phase.
- A barrier completes only once the Server thread's request queue is empty.
- Background pools never wait on a barrier.
