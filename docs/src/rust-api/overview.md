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
| batch | BlockBatch, BatchFlags, BatchReceipt, BatchReport |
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
| Tile, in a tile or entity task | Live inside the lease | Blocks inside the lease immediate, everything else deferred |
| Tile, in a listener | Live inside the lease | Deferred |
| Global, MainWindow, ServerThread | Live | Deferred |
| Foreign, which covers async and network threads | Published entity and player state plus your pending writes. Block reads fail with Error::WrongContext | Deferred |

- Writes return WriteOutcome: Immediate or Deferred.
- Deferred writes apply in submission order: blocks and player state at the end of P5 or P6, batches in P5, teleports, spawns and mob changes in P6. Your own reads see them at once.
- server.execution_context tells you where you are. Outside the game threads it reports Foreign.

## Next to the Java APIs

The [Magnetite Java API](../java-api/overview.md) offers the same ideas to Java plugins, but runs their code on the Server thread.

| Concept | Rust | Java |
|---|---|---|
| Priorities | EventPriority, Lowest to Monitor | EventPriority, LOWEST to MONITOR |
| Order | Rust listeners run first. Damage and broken blocks reach Java first | Rust Monitor listeners of joins, quits, moves, chat and commands run after Java |
| Schedulers | Tile, entity, global, main window, async | Tile.execute, region, entity, global region, Bukkit sync, async |
| Tile info | TileInfo | TileService |
| Bulk edits | BlockBatch | BlockBatch |
| Snapshots | snapshot module | SnapshotService |

## ABI

The plugin ABI is version locked. The loader refuses a plugin unless its API version, API revision and rustc version match the server exactly, so build plugins with the same toolchain and the same magnetite-api source as the server. See [Getting started](getting-started.md).
