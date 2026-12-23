# Java API overview

> **Partly available.** The entry point, the [packet service](packets.md), the [map service](maps.md), the [snapshot service](snapshots.md), [block batches](block-batch.md) and the [metrics service](metrics.md) work. The tile and threading services are planned and throw UnsupportedOperationException.

Magnetite runs unmodified Spigot and Paper plugins. Plugins keep compiling against paper-api and calling the Bukkit, Paper, region scheduler and Adventure APIs as usual.

The Magnetite Java API is an optional extension on top of paper-api. It exposes what only Magnetite has: typed packets, native map drawing, consistent snapshots, native block batches and detailed metrics today, and tiles later.

## Relation to paper-api

| Layer | Who provides it | Plugins use it for |
|---|---|---|
| paper-api 26.4.1 | Upstream PaperMC artifact, unchanged | Everything a Paper plugin already does |
| magnetite-bridge | Magnetite | Implements paper-api on top of the Rust server. Not a plugin API |
| magnetite-api | Magnetite | Extra Magnetite capabilities, this section |

- magnetite-api depends on paper-api 26.4.1.build.72-alpha and re-exports it.
- Nothing in paper-api changes meaning on Magnetite. The threading rules in [Threading](threading.md) explain where your code runs.

## Packages

| Package | Main types | Purpose |
|---|---|---|
| dev.magnetite.api | Magnetite, MagnetiteServer, MagnetiteHost | Entry point and service root |
| dev.magnetite.api.threading | ThreadingService, ExecutionContext, TickPhase, Lease, PluginMode, ParallelSafe | Where code runs and what it may touch |
| dev.magnetite.api.tile | TileService, Tile, TilePos | Lattice tiles, ownership, per-tile cost |
| dev.magnetite.api.snapshot | SnapshotService, SnapshotRequest, WorldSnapshot, EntitySnapshot, PlayerSnapshot, ChunkSnapshotView | Thread-safe consistent reads |
| dev.magnetite.api.block | BlockBatch, BatchResult, LightingMode | Native bulk block edits |
| dev.magnetite.api.packet | PacketService, PacketListener, PacketEvent, PacketType, PacketBuffers | Packets without NMS |
| dev.magnetite.api.map | MapService | Fast drawing on maps |
| dev.magnetite.api.metrics | MetricsService, TickHistogram, PhaseTiming, PluginTiming, TileTiming, ServerThreadLoad | Performance data |

## Entry point

```java
MagnetiteServer server = Magnetite.server();

server.threading();          // ThreadingService
server.tiles();              // TileService
server.snapshots();          // SnapshotService
server.packets();            // PacketService
server.maps();               // MapService
server.metrics();            // MetricsService
server.blockBatch(world);    // new BlockBatch
```

- Magnetite.server() throws IllegalStateException when the server is not Magnetite.
- Magnetite.find() returns an empty Optional instead.
- Magnetite.isMagnetite() is a boolean shortcut.

## Conventions

- Every package is null-marked with JSpecify. Only members marked @Nullable return or accept null.
- Services, Tile handles and snapshots are thread-safe.
- Builders such as BlockBatch and SnapshotRequest are single-thread and single-use.
- Futures say in their Javadoc which thread completes them.
- Snapshots say which tick they reflect. Metrics are as of the last tick.

## Pages in this section

| Page | Covers |
|---|---|
| [Getting started](getting-started.md) | Dependency, plugin.yml keys, detecting Magnetite |
| [Threading](threading.md) | Server thread, phases, parallel-safe, region schedulers |
| [Tiles](tiles.md) | Tiles, colors, leases, quarantine, Tile.execute |
| [Snapshots](snapshots.md) | Reads of the last tick and P7 captures |
| [BlockBatch](block-batch.md) | Native bulk edits in P5 |
| [Packets](packets.md) | Typed packet listeners and sends |
| [Maps](maps.md) | Drawing whole maps or parts of them |
| [Metrics](metrics.md) | TPS, MSPT, phases, tiles, plugins |
