# Threading rules for plugins

Every plugin is either **legacy** or **parallel-safe**. Legacy is the default and needs no changes.

## Declaring parallel-safe

Either line in plugin.yml marks a plugin parallel-safe:

```yaml
folia-supported: true
```

```yaml
magnetite:
  parallel-safe: true
```

Rust plugins choose per listener and per command. See [Rust events](../rust-api/events.md).

## What runs where

| | Legacy plugin | Parallel-safe plugin |
|---|---|---|
| Event listeners | Server thread, through lease lending | The worker that fires the event |
| Bukkit.isPrimaryThread in listeners | true | true only on the Server thread |
| runTask, runTaskLater, runTaskTimer | P6 on the Server thread | P6 on the Server thread |
| Async tasks | Async pool | Async pool |
| Region scheduler | P3 in the owning tile | P3 in the owning tile |
| Entity scheduler | P4, following the entity | P4, following the entity |
| Global region scheduler | P1 | P1 |
| Calls into a legacy plugin | Plain Java call | Routed to the Server thread by LegacyGate |

## What code may touch

| Location | Reads | Writes |
|---|---|---|
| Inside the current lease | Live | Immediate |
| Outside the current lease | Published state plus your own pending writes | Deferred to P5 in submission order |
| P6 main window | Live everywhere | Immediate everywhere |
| Async pool, network threads | Published state plus your own pending writes | Deferred to P5 |

- The current lease is the tile your code runs in, plus its 32 block halo.
- Lent leases count: a legacy listener for a tile event has that tile's lease.
- Spawned entities are embryos. Setters on them apply before they appear.

## Rules for legacy plugins

- Nothing changes. Paper semantics hold on the Server thread.
- Long work in a listener or sync task delays the whole server, as on Paper.
- Blocking IO belongs in async tasks.

## Rules for parallel-safe plugins

- Shared mutable state needs synchronization. Listeners run on many workers at once.
- Never block a worker on a future that completes in a later phase or on the Server thread. The barrier cannot finish, so the tick stalls.
- Do not hold your own locks while calling the API. The call may hand off to the Server thread.
- Prefer the region and entity schedulers for work tied to a place or an entity.
- Use snapshots for consistent multi-value reads from any thread.

## Common mistakes

| Mistake | Effect | Fix |
|---|---|---|
| Reading a far entity's location and expecting this tick's value | Gets last tick's published value | Expected. Use the entity scheduler for live access. |
| Writing outside the lease and reading through another plugin | The other plugin sees the old value until P5 | Overlay is per plugin. Coordinate in P6 if needed. |
| Calling join on a P6 future from a listener | Deadlock, reported by the watchdog | Chain the work with a callback instead |
