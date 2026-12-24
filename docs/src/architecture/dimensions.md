# Dimensions

Every world runs in one process and shares the tick, the thread pool and the entity store. Besides the overworld, the Nether and the End, worlds come from data packs and from plugins.

## Worlds

- Each world has a small id from the dimension registry. The vanilla three keep ids 0, 1 and 2, data pack dimensions get ids at startup and plugin worlds get them when created. Up to 256 ids exist.
- The Nether and the End can be turned off under `[worlds]` in magnetite.toml.
- Each world has its own key, name, generator, seed, spawn, chunks, chunk requests, spawning state, region folders, portal index and forced chunks.
- Each world has its own game rules, difficulty, border, clocks and weather. The advance_time and advance_weather rules of a world decide whether its clocks and weather move on.
- A world saved before it had its own clocks and weather starts with those of the overworld.
- The tick runs the overworld, then each loaded world in turn. A world's state is swapped into the game with a pointer swap that costs microseconds.
- Entities, views and chunks carry their world, so tracking, sounds, explosions and commands stay inside one world.
- A world loads when a player travels or logs in there. Only worlds with players, forced chunks, ender pearl tickets or plugin chunk tickets tick. Empty worlds are saved and unloaded at the next check, which runs every 100 ticks.
- Block behaviour follows the dimension type, such as water evaporating, fast lava, infiniburn, bed and anchor rules and daylight detectors.

## Data pack dimensions

- Packs come from the datapacks folder or from plugins that add them while the server starts.
- Dimensions in `data/<ns>/dimension/<name>.json` load like vanilla, with a noise, flat or debug generator and their dimension type.
- Custom dimension types are sent to clients after the vanilla ones.
- `execute in`, the dimension argument, teleports and respawn rules work in every world.
- Biomes in `data/<ns>/worldgen/biome` load after the vanilla ones and reach clients. A pack biome with a vanilla key replaces it.
- Pack dimensions with fixed, checkerboard, multi_noise or flat sources can use them, with their features, carvers, spawns, climate, effects and attributes.
- Chunks save pack biomes by key, and `locate`, `fillbiome` and `execute if biome` accept them.
- Structures, structure sets, template pools and `.nbt` templates of packs generate in every world whose biomes they name.
- Pack tags merge with the vanilla tags unless they set replace.
- Dimension types may use any vanilla build height. min_y and height are multiples of 16, min_y is -2032 or higher, height is at most 4064 with the top at most y 2031, and logical_height is at most height. A type outside these limits is refused, like vanilla.
- Every world keeps its own height in chunks, light, saves, packets, generation and every height check. The void floor is 64 blocks below min_y by default.

## Plugin worlds

- Bukkit createWorld with WorldCreator, getWorld, getWorlds and unloadWorld work, with the world init, load and unload events.
- A world with players in it cannot be unloaded. Unloading with save false drops unsaved changes, like Paper.
- Plugin chunk generators, biome providers and block populators work, including generator ids such as Plugin:id and the old generateChunkData API. Vanilla stages the generator keeps still run.
- bukkit.yml `worlds.<name>.generator` and `biome-provider` apply at startup. Plugin worlds reload with the generator the plugin passes again.

## Portals

| Portal | Behaviour |
|---|---|
| Nether | 80 ticks in survival, instant in creative. Coordinates scale by 8. An existing portal is found through the portal index, within 16 blocks in the Nether or 128 in the overworld, or a new one is built with vanilla placement rules. |
| End | Sends players to the obsidian platform at 100, 49, 0, which is rebuilt each time. |
| End exit | The first exit shows the credits, later ones go to the respawn point. |
| End gateway | Opens after the dragon dies and links to the outer islands. |

Mobs and items travel through portals with their passengers.

## Respawning

Players respawn at their bed or charged anchor, in that block's dimension, or at the world spawn. The dimension type decides whether beds and anchors work. In vanilla worlds beds explode in the Nether and the End, and anchors work only in the Nether.

## Files

Each world saves under `dimensions/<ns>/<path>/` with `region`, `entities`, `poi` and `data`. Plugin worlds also keep `data/minecraft/world_gen_settings.dat`. Every world keeps its unique id and the data plugins store on it in `data/paper/`, and worlds other than the overworld keep their spawn there too, like Paper 26.x. [World storage](storage.md#paper-worlds) explains how Paper worlds move over.

## Raids

Every world keeps its own raids in its data folder. A raid starts only where the dimension type and the biome allow it, so never in the Nether. Bad Omen, the boss bar and hero rewards only involve players in the raid's world.
