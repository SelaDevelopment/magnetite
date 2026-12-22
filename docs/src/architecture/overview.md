# Architecture overview

One process holds the network layer, the tick engine, an embedded JVM and native plugins.

```text
          ┌──────────────────────── magnetite, one process ──────────────────────────────┐
clients ─►│ NET I/O, tokio on its own threads: frame → AES-CFB8 → zlib → decode → tiles  │
          │                                                                             │
          │ TICK ENGINE "Lattice": work-stealing pool, 20 TPS, one global tick           │
          │  P0 Ingest      serial      promote loaded chunks, active tile set, joins    │
          │  P1 Global      serial      time, weather, border, chat, global tasks        │
          │  P2 Players     ×4 colors   movement, dig, place, use                        │
          │  P3 World       ×4 colors   block and fluid ticks, block entities            │
          │  P4 Entities    ×4 colors   entities, entity tasks                           │
          │  P5 Commit      serial      tile effects, plugin writes, other worlds        │
          │  P6 Main window Server thread: commands, Bukkit tasks, world paused          │
          │  P7 Publish     parallel    tracking, packet building → net threads          │
          │                                                                             │
          │ SERVER THREAD: drives the tick and runs all Java plugin code                 │
          │ BACKGROUND POOLS: chunk IO, worldgen, lighting. Never wait on ticks.         │
          │ EMBEDDED JVM, JDK 25: paper-api, magnetite-bridge, plugin jars               │
          │ NATIVE RUST PLUGINS: cdylib, version-locked ABI                              │
          └─────────────────────────────────────────────────────────────────────────────┘
```

## Threads

| Thread | Count | Runs |
|---|---|---|
| Network | tokio pool | Framing, crypto, compression, decode, encode |
| Workers | one per core | Tile sub-steps of P2 to P4, and P7 |
| Server thread | 1 | Drives the tick, runs P0, P1, P5 and P6, Java plugin code and lent leases. Other pages call it the coordinator in the serial phases |
| Log writer | 1 | Writes log lines to the console and logs/latest.log |
| Background | pools | Chunk IO, world generation, lighting, async plugin tasks |

## Crates

| Crate | Role |
|---|---|
| magnetite | Binary: config, startup, wiring |
| magnetite-nbt | NBT, SNBT, network NBT, serde support |
| magnetite-text | Text components in JSON and NBT, legacy codes |
| magnetite-protocol | VarInt, codecs, packet structs, framing, zlib, AES-CFB8 |
| magnetite-protocol-derive | Packet derive macro |
| magnetite-data | Tables generated from extracted vanilla data |
| magnetite-net | Listener, connection state machine, login, configuration |
| magnetite-world | Chunk cells, paletted containers, flat world generator |
| magnetite-anvil | Vanilla compatible region files, chunk data and background world IO |
| magnetite-block | Vanilla block behaviour: placement, shape updates, ticks and interactions |
| magnetite-chunkgen | Background chunk generation pipeline |
| magnetite-worldgen | Vanilla world generation: noise, surface, carvers, features and structures |
| magnetite-command | Vanilla command tree, parsing, suggestions and command implementations |
| magnetite-inventory | Menus, slots, click logic and recipes, independent of the game |
| magnetite-light | Vanilla sky and block light engine |
| magnetite-lattice | Tiles, colors, leases, escape queue, phases, scheduler |
| magnetite-entity | Entity storage, published entity state, physics, items and mob AI |
| magnetite-api | Public Rust plugin API |
| magnetite-jvm | JVM host, Server thread, request queue, FFM function table |
| magnetite-native | Loader and runtime for native Rust plugins: event bus, schedulers, commands |

The java directory holds the extractor, the codec oracle, the generator of the API bases, the public Java API and the bridge.

## Design rules

- One global tick at 20 TPS. Parallelism comes from tiles, not from separate clocks.
- No global lock. Ownership follows leases, checked by the borrow checker.
- Readers never block. Hot state is published behind sequence locks.
- The Server thread serves lent events while a stage runs, so workers and plugins never wait on each other in a circle. A plugin read outside its lease stops the other tiles for at most 100 ms.
- No Mojang code or data in the repository. See [Legal rules](../contributing/legal.md).
