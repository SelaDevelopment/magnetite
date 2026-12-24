# Threading rules for plugins

All Java plugins run on the Server thread and need no changes. Only async tasks and Rust plugins run beside it.

## Folia plugins

```yaml
folia-supported: true
```

A plugin with this line in plugin.yml or paper-plugin.yml loads and works. The region, entity and global region schedulers run its tasks. It does not run in parallel yet: its listeners and tasks use the Server thread like those of every other Java plugin.

Rust plugins do run on the tile workers. See [Rust events](../rust-api/events.md).

## What runs where

| Java plugin code | Runs |
|---|---|
| Event listeners | Server thread. A tile worker that fires an event lends its lease and waits |
| Async events, such as AsyncPlayerPreLoginEvent | The thread that fires them |
| Commands | P6 on the Server thread |
| runTask, runTaskLater, runTaskTimer | P6 on the Server thread |
| Tile.execute of the [Magnetite API](../java-api/tiles.md) | Start of P3 on the Server thread |
| Global region and region scheduler | P6 on the Server thread, after Bukkit tasks |
| Entity scheduler | P6 on the Server thread, after region tasks |
| Async tasks, async scheduler | Async pool |
| World generators | World generation workers, in parallel |
| Packet handlers in the Netty pipeline | Network threads |

Bukkit.isPrimaryThread is true only on the Server thread. [Tick phases](../architecture/tick-phases.md) explains names such as P6.

## What code may touch

| Location | Reads | Writes |
|---|---|---|
| The entity an event is about | Live | Immediate |
| Anything else during an event of a tile | Live. Outside the lease the other tiles stop for the read | Queued and applied in P5 in submission order |
| P6 main window | Live everywhere | Immediate everywhere |

- The lease is the tile that fired the event, plus its 32 block halo.
- Queued teleports and block changes show up in later reads at once, for every plugin.
- Spawned entities are embryos. Setters on them apply before they appear.
- Off the Server thread, use only what Paper allows there.

## Rules

- Paper semantics hold on the Server thread.
- Long work in a listener or sync task delays the whole server, as on Paper.
- Blocking IO belongs in async tasks.
- Never wait on the Server thread for a future that completes in a later phase. The tick stalls.

## Common mistakes

| Mistake | Effect | Fix |
|---|---|---|
| Calling join on a P6 future from a listener | Deadlock. The watchdog stops the server after max-tick-time | Chain the work with a callback instead |
| Expecting folia-supported to make a plugin faster | It still uses the Server thread | Move heavy work to async tasks |
