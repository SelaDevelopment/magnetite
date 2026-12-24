# World storage

Magnetite reads and writes the vanilla 26.4.1 world format, data version 5141. Worlds move between Magnetite and vanilla or Paper 26.4.1 without conversion.

## Layout

The world folder is named by `level-name` in server.properties, `world` by default.

| Path | Contents |
|---|---|
| `level.dat` | Core world fields |
| `data/minecraft/*.dat` | Seed and world gen settings, weather, clocks, game rules, scheduled events, scoreboard, boss bars, command storage, random sequences and maps |
| `dimensions/<ns>/<path>/region/r.x.z.mca` | Chunks of each world, such as minecraft/overworld or a data pack or plugin world |
| `dimensions/<ns>/<path>/entities/r.x.z.mca` | Mobs, items and other entities per chunk |
| `dimensions/<ns>/<path>/poi/r.x.z.mca` | Points of interest with their free tickets |
| `dimensions/<ns>/<path>/data/minecraft/*.dat` | World border, clocks, weather and game rules, forced chunks as chunk_tickets, the raids and the wandering trader of that world, the dragon fight in the end, generator settings for plugin worlds, and the level data Paper keeps for each world |
| `dimensions/<ns>/<path>/data/paper/*.dat` | The unique id and plugin data of each world, the spawn of worlds other than the overworld and the overworld settings Paper reads, as Paper writes them |
| `players/data/<uuid>.dat` | Player position, dimension, inventory, equipment, health, food, experience, effects, the ridden vehicle as RootVehicle and ender pearls in flight |
| `players/advancements`, `players/stats` | Advancement progress and statistics |
| `session.lock` | Held while the server runs |

## Region files

- 4 KiB sectors with the vanilla header and timestamps.
- Compression follows `region-file-compression`: deflate, lz4 or none. Gzip files are read too.
- Chunks larger than 1 MiB go to external `.mcc` files.
- Chunks hold block palettes, one biome per block as in 26.4, sky and block light, block entities, scheduled block and fluid ticks, structure starts and references, and heightmaps.

## Entities

- Fields Magnetite does not model are kept as loaded and written back. Entity kinds Magnetite cannot run are kept raw.
- Lightning, fishing bobbers and leash knots are not saved, like vanilla. Knots are rebuilt from the leads on load.
- Owners are saved as UUIDs and found again once the owner is near.
- Block states in palettes use the vanilla id and lowercase properties form.

## Generation state

Decoration writes into neighbouring chunks, so chunks that are generated but not final are saved as vanilla proto chunks. After a restart, exactly the chunks that were never decorated get decorated, and none twice.

These chunks keep everything generation placed in them: block entities, entities, scheduled block and fluid ticks, and structure starts and references. All of it reaches the game once the chunk is complete.

Decoration next to a complete chunk changes nothing in it except for ores, which are written straight into its sections like vanilla.

Blocks that need a shape update or a fluid tick after generation are saved in the chunk's `PostProcessing` lists. Magnetite runs them once when the chunk starts ticking.

## IO model

- A background thread per folder writes region files. Reads happen on the thread that asks and see queued writes.
- Chunks load on the generation worker threads. Teleports and spawns into unloaded land, point of interest records and flat worlds of bare layers are still read during the tick.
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

## Paper worlds

Paper keeps the seed, the generators, game rules, weather, clocks and scheduled events of each world in the data folder of that world. A world another server saved last is read from there first. When the overworld has these files, Magnetite saves them in both places and also updates the settings Paper reads for the overworld, so the world can go back to Paper.

Each world keeps its unique id in `data/paper/metadata.dat` beside the plugin data in `persistent_data_container.dat`. Without them the overworld takes the id in a `uid.dat` file of the world folder. Otherwise a world takes the id earlier Magnetite builds gave it from its name. The id is written down on the next save.

Each vanilla dimension is made with the generator, seed and structure setting the world saved, so a world keeps its terrain when server.properties changes. Worlds saved by builds that did not keep the generator take the level type of server.properties once and keep it from then on.

## Older worlds

Worlds from 26.3 and 26.4 open directly. Magnetite applies the 26.4 chunk fixes as it reads each chunk: the biome move, the blending data and the fluid renames. Older status names and light from older light engines are fixed too. It rebuilds per block biomes from the saved noise biomes the way vanilla does, and writes the chunk back in the 26.4 layout on the next save. The height maps of finished chunks are always worked out from their blocks, so the height map fix of 26.4.1 needs no extra step.

The biome rebuild reads each neighbour the way the vanilla biomes step does:

1. A chunk the game holds lends its current block biomes, edits not saved yet included.
2. A chunk still in generation lends its noise biomes, or its block biomes once decorated.
3. A saved chunk lends what the disk holds.
4. A chunk nobody made yet gets the noise biomes the generator would give it. In a flat world that is the world's one biome.

Chunks saved before decoration keep the noise biomes their own noise biomes step made, like a vanilla proto chunk.

Worlds from versions before 26.3 are upgraded once with vanilla's `--forceUpgrade`. A full Rust DataFixer is out of scope.

- The server does not start on a world that still has the folder layout of an older version, and names the upgrade step.
- A saved chunk from 1.17 or older, or one with damaged contents, is made again. The saved one is kept first in the `unreadable_chunks` folder of its dimension, as region files. A chunk whose stored bytes cannot be unpacked is made again too, and its bytes are kept there in a file that ends with `.damaged`.
- A file that cannot be opened at all, for example because the disk fails, is never replaced. The chunk is made for the players around it and its changes are not saved until the stored one loads again. A player whose data cannot be opened is asked to try again later. Operators, whitelist and bans whose file cannot be opened at the start stay as they are on the disk, and changes to them end with the next start.
- Player data and `level.dat` fall back to the copy from before the last save. A damaged file is kept beside it with `.damaged` behind its name. The server does not start with a damaged `level.dat` that has no such copy, or with a world another server holds.

Generation beside a chunk the game holds reads its blocks as they are now. This matters in worlds whose edge chunks were deleted, as a changed chunk there is saved before its new neighbours are made.

### Terrain blending

New terrain blends into old chunks like vanilla. A chunk counts as old when a version before the blending change saved it or it carries blending data, and it stays old.

- New chunks within seven chunks of an old one blend their noise biomes, surface height, density and carvers into it.
- Old chunks sample their edges once per load. A chunk the game holds is read as it is now, changes not saved yet included. Other chunks are read from their last save.
- The sampled heights are saved with the blending data, so later terrain blends against the same heights.
- An old chunk that Magnetite decorates records the leaves and fluids at its edges for post processing.

### Below zero retrogen

Chunks that a version before the build height grew saved, and that an optimized world left waiting, still get the vanilla retrogen:

- New ground is generated below y 0, blended into the old chunk.
- The old bedrock floor from y 0 to 4 turns to deepslate.
- Columns whose old floor had a hole stay open below it.
- Decoration writes only below y 0.
- Structure starts the chunk was saved with are kept. New starts are added only when the whole structure is below y 0.
