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

Each block name maps to one behaviour through its vanilla class, extracted from the vanilla jar.

## When it runs

| Phase | Work |
|---|---|
| P2 players | Digging, placing and using items, inside the player's tile lease |
| P3 world | Due block and fluid ticks, random ticks, precipitation, block entity tickers, per tile |
| P5 commit | Relighting, block and block entity updates to clients, block events, drops, spawned entities, features |

Writes go straight into the leased chunks. Their side effects are collected per tile and applied in P5, so tiles never touch each other's chunks.

## Light

Changed blocks are relit in P5 by the vanilla light engine port, in parallel waves of chunks that keep vanilla's order. Only changed sections are sent to clients.

In a flat world of bare layers, without structures or features, a fresh chunk is lit once per layout. Later chunks copy that light when their neighbours hold the same blocks, and get the full light otherwise.

## Game events and vibrations

- All 61 vanilla game events, with their radius, vibration frequency and tags.
- Blocks and entities queue events during their stage. The tick thread delivers them right after P2 and again when P5 applies the work of the tiles, so a tile never reaches into another.
- Listeners are found per chunk section, never by scanning the world. Block listeners are sculk sensors, calibrated sensors, shriekers and catalysts. Entity listeners are wardens and allays.
- Wool occludes vibrations. Sneaking silences steps and the other events vanilla lists, and wardens, wool items and dampening blocks make none.
- Experience from a death travels with the entity die event, so a nearby sculk catalyst can take it.

## Behaviour notes

- Dispensers run every vanilla dispense behaviour, including shearing, equipping armor and saddles on mobs, placing carved pumpkins and wither skulls, and filling bottles.
- Composters act as a container for hoppers and droppers.
- Pistons push and carry entities like vanilla, including slime bounce and honey carry.
- Explosions follow the tnt_explodes and mob_griefing rules and the three explosion drop decay rules.
- New chunks get their first animals like vanilla. Flat, debug and plugin worlds that turn mob generation off skip it.
- Natural spawning covers all seven mob categories. Each type follows its vanilla spawn placement, heightmap and rules, with the distance, spawn list and structure override rules, empty overrides included. Spawn costs apply level wide in cost biomes.
- Spawn groups share variants, babies and jockeys. Creatures from chunk generation fire CreatureSpawnEvent with the CHUNK_GEN reason.
- Biome feature lists accept tags and inline features.
- Conduits count their frame, give conduit power to players in water or rain within their range, and hurt a hostile mob in water or rain within eight blocks once the frame is complete.
- Beds follow the bed rules of the dimension and tell a player why it cannot sleep, such as monsters nearby or a covered bed. A straw bed falls apart when the player leaves it and sets no respawn point.
- Beacons only affect non-spectator players in their own world, and their beam reaches that world's top.
- Trial spawners track their mobs like vanilla, and support ominous equipment, custom spawn rules and inline configs. A mob that dies, unloads, changes dimension or goes 47 blocks away is dropped. Each player is rewarded once.
- Players crouch, crawl, swim and glide in the pose that fits the space around them, and others see it.
- An arrow breaks on what it hurts and bounces off what it cannot hurt. It sticks in the body and falls out later. A thrown trident always falls off its target, so it can be picked up again. Tipped arrows give an eighth of the potion's duration.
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
- Mob loot sees the killer, so fire aspect cooks, skeletons make creepers drop discs, frogs make slimes drop slime balls and magma cubes drop the froglight of the frog's variant.
- Block loot sees the entity that broke the block, be it a player, a mob, a projectile or a blast. Snow and chorus flowers drop nothing without one, and a blast thins its drops through the tables themselves.
- Players show the armor in their body slot and their saddle to others and drop both when they die.
- Zombies of every kind trample turtle eggs when mob griefing is on, and hunt villagers, wandering traders, iron golems and baby turtles on land. A drowned goes for a player on land only at night. A hurt zombie calls the others of its kind, never zombified piglins.
- Drowned head for water by day. At night they swim up to the surface and walk ashore, and they swim freely toward prey in the water.
- Fish, squid, dolphins, axolotls, nautiluses, bees, parrots, allays, ghasts, blazes, vexes and phantoms steer and glide with their own speeds in water and air, and look for a way around blocks.
- Axolotls play dead when they are badly hurt, rest for two minutes after a hunt and help the player that killed their prey. The bucket keeps that rest.
- Phantoms circle above their target, swoop down and stay away from cats.
- Frogs pull small slimes and magma cubes in with their tongue, leap to lily pads and dripleaves, croak, and look for land when they swim.
- Zombies, husks, zombie villagers and zombified piglins charge with a spear they hold, run off and come again. The faster they close in, the harder the hit.
- Zombies walk from one claimed point of a village to the next at night. Some spawn able to break wooden doors, which takes 12 seconds and works only on hard.
- Leather boots and the powder snow walkable mobs walk on powder snow, scaffolding holds what stands on top until it sneaks, and striders stand on still lava.
- Parrots copy the voices of mobs within 20 blocks, from a player's shoulder too.
- Mobs in the burn_in_daylight tag burn in sunlight, so data packs can change who burns.
- A thrown snowball or ice ball that hurts runs the post attack enchantments of its item and of the target's armor. Fire aspect does nothing on one, as it needs a direct hit.
- The effect immunity tags keep effects off players as well as mobs.
- A lily pad or frogspawn aimed at water at the top of the world says it is too high.
- Piglins drop the items they carry when they die.
- Piglins pick up gold, admire it for six seconds and trade gold ingots for goods. A hit ends the trade, and the hits of players keep them from trading for twenty seconds.
- Mobs that pick up items compare them by damage, armor, enchantments and wear, and swap only for something better. What they took always drops.
- A raid wave without a leader sends its raiders to the ominous banner on the ground, and the one that takes it leads.
- Foxes carry and eat food, dolphins play with items in water, and pandas sit down to eat bamboo and cake.
- A mob in the front seat leads the mob it rides, so riders with spears charge with their mount. Slimes lead nobody, and raiders leave ravagers to themselves.
- Neutral mobs stay angry for their saved time, forget it when their target dies and call others of their kind.
- Mobs that structures place roll their gear, variants and jockeys like other spawns and never despawn.
- Every hostile and neutral mob strikes back at whatever hurt it, be it a player or another mob. Bees, wolves, blazes, silverfish, endermites, vexes, shulkers and illagers also call their kind. Raiders forgive raiders, drowned forgive drowned and shulkers forgive shulkers.
- An angry bee chases its target and stings once, which leaves a stinger and poison by difficulty. A bee without its sting stays out of the hive and dies some time later.
- Skeletons and their kinds shoot with the enchantments of their bow and the arrows in their other hand. Strays, bogged and parched tip their arrows, and wither skeletons set them on fire.
- The box and eye height of every entity follow its age, size, pose and scale attribute, and hits, seats, sight and pathfinding use that size.
- A container that still holds a loot table fills once, unless loot.auto_replenish is on in magnetite.toml. It fills when a player opens it, when a hopper, dropper, dispenser or comparator reaches it, when a command or plugin reads its slots, or when it breaks. Chest minecarts and chest boats do the same.

## Parity

- Unit tests run each behaviour on an in-memory level, with expected values taken from the vanilla source.
- Redstone timing is checked tick by tick against a real vanilla server driven through its console.
- Worldgen and light are checked block by block against vanilla dumps.
