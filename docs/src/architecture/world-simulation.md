# World simulation

Block behaviour lives in the `magnetite-block` crate. It runs on any world that implements its `Level` trait, so the same code runs inside a tile lease, on the tick thread and in unit tests.

## Pieces

| Area | Where | Covers |
|---|---|---|
| Updates | `update.rs` | Vanilla setBlock flags, the queued neighbour updater, shape updates, block breaking with drops |
| Blocks | `blocks/` | Placement, survival, shapes and use for every non ticking block, block entities, portals |
| Ticking | `ticking/` | Fluids, falling blocks, crops and plants, spreading, fire, weather, bone meal, block contact effects |
| Redstone | `redstone/` | Wire, torches, repeaters, comparators, sources, pistons, rails, dispensers, droppers, hoppers |
| Items | `items/` | Tools, buckets, brushes, signs and other item uses on blocks |
| Loot | `loot.rs` | Block loot tables with tool, enchantment and explosion conditions |

Each block name maps to one behaviour through its vanilla class, extracted from the 26.3 jar.

## When it runs

| Phase | Work |
|---|---|
| P2 players | Digging, placing and using items, inside the player's tile lease |
| P3 world | Due block and fluid ticks, random ticks, precipitation, block entity tickers, per tile |
| P5 commit | Relighting, block and block entity updates to clients, block events, drops, spawned entities, features |

Writes go straight into the leased chunks. Their side effects are collected per tile and applied in P5, so tiles never touch each other's chunks.

## Light

Changed blocks are relit in P5 by the vanilla light engine port, in parallel waves of chunks that keep vanilla's order. Only changed sections are sent to clients.

A fresh flat world chunk is lit once per layout. Later chunks copy that light when their neighbours hold the same blocks, and get the full light otherwise.

## Game events and vibrations

- All 61 vanilla game events, with their radius, vibration frequency and tags.
- Blocks and entities queue events during their stage. The tick thread delivers them right after P2 and at the end of P5, so a tile never reaches into another.
- Listeners are found per chunk section, never by scanning the world. Block listeners are sculk sensors, calibrated sensors, shriekers and catalysts. Entity listeners are wardens and allays.
- Wool occludes vibrations, sneaking players and dampening items emit none.
- Experience from a death travels with the entity die event, so a nearby sculk catalyst can take it.

## Behaviour notes

- Dispensers run every vanilla dispense behaviour, including shearing, equipping armor and saddles on mobs, placing carved pumpkins and wither skulls, and filling bottles.
- Composters act as a container for hoppers and droppers.
- Pistons push and carry entities like vanilla, including slime bounce and honey carry.
- Explosions follow the tnt_explodes and mobGriefing rules and the three explosion drop decay rules.
- New chunks get their first animals like vanilla. Flat, debug and plugin worlds that turn mob generation off skip it.
- Natural spawning covers all seven mob categories. Each type follows its vanilla spawn placement, heightmap and rules, with the distance, spawn list and structure override rules, empty overrides included. Spawn costs apply level wide in cost biomes.
- Spawn groups share variants, babies and jockeys. Creatures from chunk generation fire CreatureSpawnEvent with the CHUNK_GEN reason.
- Biome feature lists accept tags and inline features.
- Beacons only affect non-spectator players in their own world, and their beam reaches that world's top.
- Trial spawners track their mobs like vanilla, and support ominous equipment, custom spawn rules and inline configs. A mob that dies, unloads, changes dimension or goes 47 blocks away is dropped. Each player is rewarded once.
- The pvp game rule and team friendly fire guard every way a player hurts another: melee, spears, projectiles, fireballs and plugin damage. Arrows pass through players their shooter can't hurt.

## Mob notes

- Sneaking, invisibility and mob heads shorten how far villagers and traders see a player. Villagers hold up the trade for the item a nearby player holds.
- Villagers walk to and watch their trading player, and one player trades with a merchant at a time. Heroes of the village get profession gifts. After a won raid, villagers under open sky celebrate with fireworks.
- Wandering traders drink invisibility at night and milk by day, flee zombies and illagers and stay within 16 blocks of their spawn.
- Nautiluses tame with pufferfish, breed with fish, and take a saddle and armor. A saddled tamed nautilus is steered by its rider and dashes on jump.
- A bucket scoops up an unlit adult sulfur cube with its swallowed block.
- A player's hit turns a wind charge and takes ownership. Breezes take no damage from breezes.
- Fireballs speed up as they fly and leave only with their chunk. A hit or any projectile turns a ghast fireball or wind charge along the shooter's view with the shooter as owner, and a breeze sends any fireball back once. Dragon fireballs leave a harming cloud.
- Wither skulls apply wither by difficulty and heal their owner on a kill. Small fireballs set fire, which mob owners need mob griefing for.
- Burning projectiles prime TNT owned by the shooter.
- Tamed nautiluses stay within 32 blocks of home, 16 when saddled, and leashed ones within 5 of the holder.
- Hitting a creaking makes its heart call out. Breaking the heart makes the creaking twitch and crumble 45 ticks later.
- Blasts blame the creeper, the fireball owner or whoever lit the TNT.
- Witches heal raiders during a raid and lead moving targets.
- Adult hoglins and zoglins throw what they hit, even through a shield. Ravagers break leaves with mob griefing on.
- Turtles swim home through water to lay, and drop a scute when they grow up.
- The mob_drops rule gates armadillo shedding, the turtle scute and breeding experience.
- Mobs save only permanent attribute modifiers, like vanilla.
- Mob loot sees the killer, so fire aspect cooks, skeletons make creepers drop discs and frogs make slimes drop slime balls.

## Parity

- Unit tests run each behaviour on an in-memory level, with expected values taken from the vanilla source.
- Redstone timing is checked tick by tick against a real vanilla server driven through its console.
- Worldgen and light are checked block by block against vanilla dumps.
