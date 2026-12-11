# Storage

Magnetite reads and writes the vanilla 26.3 world format, data version 5023. Worlds move between Magnetite and vanilla or Paper 26.3 without conversion.

## Layout

The world folder is named by `level-name` in server.properties, `world` by default.

| Path | Contents |
|---|---|
| `level.dat` | Core world fields |
| `data/minecraft/*.dat` | Seed and world gen settings, weather, clocks, game rules, scheduled events, scoreboard, boss bars, command storage, random sequences |
| `dimensions/<ns>/<path>/region/r.x.z.mca` | Chunks of each world, such as minecraft/overworld or a data pack or plugin world |
| `dimensions/<ns>/<path>/entities/r.x.z.mca` | Mobs, items and other entities per chunk |
| `dimensions/<ns>/<path>/poi/r.x.z.mca` | Points of interest with their free tickets |
| `dimensions/<ns>/<path>/data/minecraft/*.dat` | World border, forced chunks as chunk_tickets, raids in the overworld, the dragon fight in the end, generator settings for plugin worlds |
| `dimensions/<ns>/<path>/data/paper/*.dat` | Spawn and metadata of worlds other than the overworld, as Paper writes them |
| `players/data/<uuid>.dat` | Player position, dimension, inventory, equipment, health, food, experience, effects, the ridden vehicle as RootVehicle and ender pearls in flight |
| `players/advancements`, `players/stats` | Advancement progress and statistics |
| `session.lock` | Held while the server runs |

## Region files

- 4 KiB sectors with the vanilla header and timestamps.
- Compression follows `region-file-compression`: deflate, lz4 or none. Gzip files are read too.
- Chunks larger than 1 MiB go to external `.mcc` files.
- Chunks hold block and biome palettes, sky and block light, block entities, scheduled block and fluid ticks, structure starts and references, and heightmaps.

## Entities

- Fields Magnetite does not model are kept as loaded and written back. Entity kinds Magnetite cannot run are kept raw.
- Lightning, fishing bobbers and leash knots are not saved, like vanilla. Knots are rebuilt from the leads on load.
- Owners are saved as UUIDs and found again once the owner is near.
- Block states in palettes use the vanilla id and lowercase properties form.

## Generation state

Decoration writes into neighbouring chunks, so chunks that are generated but not final are saved as vanilla proto chunks. After a restart, exactly the chunks that were never decorated get decorated, and none twice.

## IO model

- A background thread per folder reads and writes region files. Reads see queued writes.
- Chunks load on the generation worker threads, so the tick never waits on disk.
- A tick takes finished chunks, those nearest players first, in the time its other work leaves below 40 ms and at least 4 ms. Bursts wait for the next tick.
- Unloaded chunks are saved when they have changes.
- Autosave runs every 6000 ticks, spread over 600 ticks so no single tick spikes. Player files go 64 per tick.

## Commands

| Command | Effect |
|---|---|
| `save-all` | Saves everything, `flush` waits for the disk |
| `save-off` | Stops autosave |
| `save-on` | Starts autosave again |

`stop` and shutdown always save everything first.

## Older worlds

Worlds from older versions are upgraded once with vanilla's `--forceUpgrade`. A Rust DataFixer is out of scope.
