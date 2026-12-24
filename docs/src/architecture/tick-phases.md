# Tick phases

Every tick runs eight phases in order. The overworld runs through all of them. The other loaded worlds run their own ingest, player, world and entity stages one after another inside P5. Target: 50 ms per tick.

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

The coordinator and the Server thread are the same thread. Java listeners always run on it, also for events fired by workers. See [The Server thread](server-thread.md).

| Phase | Runs on | Parallel | Plugin code |
|---|---|---|---|
| P0 Ingest | Coordinator | No | Join, quit and chunk events |
| P1 Global | Coordinator | No | Chat events, global tasks of Rust plugins |
| P2 Players | Workers | Four color sub-steps | Player events |
| P3 World | Workers | Four color sub-steps | Block events, tile tasks |
| P4 Entities | Workers | Four color sub-steps | Entity events, entity tasks of Rust plugins |
| P5 Commit | Coordinator | No | Events of the other worlds, vehicles, portals and raids |
| P6 Main window | Server thread | No | Commands, every Bukkit and Paper scheduler task, tick events |
| P7 Publish | Workers | Yes, read only | Chunk and entity tracking events, on the Server thread |

## P0 Ingest

- Promote chunks that finished loading on the IO pool, nearest players first, in the spare time of the tick.
- Take joins and quits for about 8 ms each, so a crowd is spread over a few ticks.
- Update the active tile set.
- Most chunks join here. Teleports and spawns into unloaded land load theirs in P5 or P6.

## P1 Global

- World time, weather, world border.
- Tab list and chat, with the chat events of plugins.
- Global scheduler tasks of Rust plugins.

## P2 Players

- Movement with validation, digging, placing, using items.
- Commands and chat lines are only collected here. Commands run in P6 and chat goes out in P1.
- Hot events such as moves are batched per tile, so the Server thread gets one handoff per tile.
- Reach is far below the 32 block halo, so player actions never leave the lease.

## P3 World

- Scheduled block and fluid ticks, random ticks, block entities.
- Tile scheduler tasks of Rust plugins run here in their owning tile.
- [Tile tasks of Java plugins](../java-api/tiles.md#tileexecute) run first, one after another on the Server thread. Those of the other worlds run at the same point.

## P4 Entities

- Mob spawning, entity AI and physics.
- Entity scheduler tasks of Rust plugins follow their entity into whatever tile it is in.

## P5 Commit

- Has the whole world to itself.
- Applies teleports and the work tiles collected: relighting, block updates, drops and spawned entities.
- Moves vehicles and sends entities through portals.
- Saves chunks and players that are due.
- Runs the other loaded worlds, then raids, traders, boss bars, spawners and hives.
- Applies the writes plugins queued, one kind after another, each kind in submission order.

## P6 Main window

- Runs on the Server thread while the whole world is paused. Everything is live and writable.
- Player, console and RCON commands.
- Bukkit runTask, runTaskLater and runTaskTimer, callSyncMethod completions, then the tasks of Paper's global region, region and entity schedulers.
- Paper's ServerTickStartEvent and ServerTickEndEvent fire before and after the scheduler tasks. The tick events of Rust plugins fire at the start and end of the window.

## P7 Publish

- Read only, parallel.
- Entity tracking, chunk and entity packet building. Broadcast packets are encoded once and shared.
- Publishes the state that off-tile readers see during the next tick.
- Plugins then hear which chunks and entities players started or stopped seeing.

## Barriers

- A barrier separates every color sub-step and every phase.
- A barrier completes only once the Server thread's request queue is empty.
- Background pools never wait on a barrier.

## Empty server

After `pause-when-empty-seconds` without players the phases stop. Connections, commands and plugin tasks still run.
