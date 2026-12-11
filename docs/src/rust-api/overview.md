# Rust API overview

The magnetite-api crate is the public API for native plugins. Plugins are cdylib crates loaded by the server.

```sh
cargo doc -p magnetite-api --open
```

## Shape

- **Traits for behaviour.** Server, World, Entity, Player, TileInfo, EventBus and the other backends are traits the server implements.
- **Concrete data.** Positions, keys, components, snapshots, batches and command trees are plain types you build and test without a server.
- **Handles.** PlayerHandle, EntityHandle and WorldHandle are cheap clones that compare by id. Keep them anywhere.
- **Facades.** PluginContext hands out typed registries and schedulers bound to your plugin.

## Modules

| Module | Contents |
|---|---|
| plugin | Plugin, PluginContext, PluginDescriptor, Logger, AbiStamp, the export macro |
| event | Event, Cancellable, EventPriority, EventRegistry, built-in events |
| scheduler | Tile, entity, global, main window and async schedulers, TaskHandle, Ticks |
| world | WorldHandle, World, BlockPos, ChunkPos, Vec3, Location, BlockState |
| entity | EntityId, EntityHandle, PlayerHandle, Entity, Player, GameMode |
| tile | TilePos, TileId, TileColor, TileGeometry, TileInfo, TileStats, OutOfLease |
| tick | Phase, ExecutionContext, Affinity, WriteOutcome |
| snapshot | EntitySnapshot, PlayerSnapshot, RegionSnapshot |
| batch | BlockBatch, BatchFlags, BatchReport |
| command | Command builder, ArgumentType, CommandContext, CommandSource |
| packet | PacketFilter, PacketEvent, PacketListener, VarInt helpers |
| text | Component, Style, TextColor, NamedColor |
| config | Typed TOML config loading |
| key | Namespaced Key |
| server | Server, ServerVersion, ServerSettings |
| error | Error, Result |
| prelude | Everything a typical plugin needs |

## Threading in one table

Every call is safe from any thread. What it does depends on where you are:

| ExecutionContext | Reads | Writes |
|---|---|---|
| Tile, own or lent | Live inside the lease | Immediate inside the lease, deferred outside |
| Global, P1 | World-level state live, chunks published | Deferred |
| MainWindow, P6 | Live everywhere | Immediate everywhere |
| Commit, P5 | Live everywhere | Immediate everywhere |
| Async, Network, Foreign | Published state plus your pending writes | Deferred |

- Writes return WriteOutcome: Immediate or Deferred.
- Deferred writes apply in P5 in submission order. Your own reads see them at once.
- server.execution_context tells you where you are.

## Same model as Java

| Concept | Rust | Java |
|---|---|---|
| Priorities | EventPriority, Lowest to Monitor | EventPriority, LOWEST to MONITOR |
| Order at equal priority | Rust listeners first | Then Java listeners |
| Schedulers | Tile, entity, global, main window, async | Region, entity, global region, Bukkit sync, async |
| Tile info | TileInfo | TileInfo |
| Bulk edits | BlockBatch | BlockBatch |
| Snapshots | snapshot module | Snapshot API |

## ABI

The plugin ABI is version locked. The loader refuses a plugin unless its API version, API revision and rustc version match the server exactly, so build plugins with the same toolchain and the same magnetite-api source as the server. See [Getting started](getting-started.md).
