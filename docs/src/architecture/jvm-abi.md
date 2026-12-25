# JVM bridge ABI

Version 5. Rust and the Java bridge share one native table. Rust allocates it, Java fills the upcall slots.

## Startup

1. Rust loads jvm.dll or libjvm.so and creates the JVM on the tick thread.
2. Rust calls the static method dev.magnetite.bridge.Bootstrap.init with the table address and ABI version 5.
3. Java renames the calling thread to Server thread, binds the downcalls, writes upcall stubs into the table, loads and enables plugins.
4. Every upcall runs on that same Server thread, except the events ServerListPing, Configure, ConfigureAnswer, Handshake, PreLogin, Reconfigure, EntryPlace, Query, the structure events, BlockEntityLost and the profile events, which run on workers. The channel upcalls run on network threads and the generator stub on world generation workers.

## Layout

All slots are 8 bytes. Slot i sits at byte offset 8 plus 8 times i. The table is 464 bytes.

| Offset | Field | Kind |
|---|---|---|
| 0 | abi version, 32 bits | header |
| 4 | table size in bytes, 32 bits | header |

- Java also accepts a version 1 table of 176 bytes with slots 0 to 20, a version 2 table of 408 bytes with slots 0 to 49, a version 3 table of 424 bytes with slots 0 to 51, and a version 4 table of 432 bytes with slots 0 to 52. Newer features then stay on their Java fallbacks.
- Java requires at least the event kinds of the table version, five for version 1, nine for version 2, 48 for version 3, 64 for version 4 and 145 for version 5.

### Version 1 slots

| Slot | Name | Signature | Notes |
|---|---|---|---|
| 0 | log | void, int level, ptr utf8, int len | Levels 0 trace to 4 error |
| 1 | current_tick | long | Any thread |
| 2 | online_players | int, ptr int out, int cap | Writes entity ids, returns total count |
| 3 | player_name | int, int id, ptr out, int cap | Returns utf8 length or minus one |
| 4 | player_uuid | int, int id, ptr long out | Writes most then least significant bits |
| 5 | player_location | int, int id, ptr double out | x, y, z, yaw, pitch. Includes pending teleports |
| 6 | player_send_message | int, int id, ptr json, int len | Component as JSON text |
| 7 | player_kick | int, int id, ptr json, int len | |
| 8 | player_teleport | int, int id, ptr double pos | x, y, z, yaw, pitch. Applied in the next commit phase, returns 1 |
| 9 | broadcast | void, ptr json, int len | |
| 10 | reserved_tile | long | Not used, zero |
| 11 | up_run_tasks | void, long tick | Main window, runs sync tasks. Minus two comes at the start of P3 and runs the tasks of tiles. Minus one comes between two ticks. It sends the packets that wait for the Server thread, answers questions of other threads for about 2 ms and completes chunk loads |
| 12 | up_player_join | void, int id | Called after the player spawns |
| 13 | up_player_quit | void, int id | |
| 14 | up_player_moves | void, int count, ptr int ids, ptr double moves, ptr byte cancelled | Ten doubles per move, from then to |
| 15 | up_player_chat | int, int id, ptr utf8, int len | 0 lets Rust broadcast, 1 when Java handled it, 2 or more is a ticket for op 40 |
| 16 | up_player_command | int, int id, ptr utf8, int len | 0 lets Rust run the line, 1 when a plugin ran it, 2 when a listener cancelled it |
| 17 | up_shutdown | void | Disables plugins |
| 18 | event_flags | ptr byte | Rust owned, one byte per event kind |
| 19 | event_kinds | long | Number of flag bytes |
| 20 | up_noop | void | Benchmark upcall |

### Version 2 slots

| Slot | Name | Signature | Thread |
|---|---|---|---|
| 21 | up_commands | int, int player, ptr out, int cap | Server thread |
| 22 | up_tab_complete | int, int player, ptr utf8, int len, ptr out, int cap | Server thread |
| 23 | up_console_command | int, ptr utf8, int len | Server thread |
| 24 | player_op_level | int, int id | Any, leaf |
| 25 | player_set_op_level | int, int id, int level | Any |
| 26 | reserved | long | Not used, zero |
| 27 | up_player_login | int, int id, ptr out, int cap | Server thread, before the player spawns |
| 28 | player_state | int, int id, ptr long out | Any, leaf |
| 29 | player_set_state | int, int id, int field, long value | Any |
| 30 | player_address | int, int id, ptr byte out, int cap | Any, leaf |
| 31 | player_client_info | int, int id, int kind, ptr out, int cap | Any, leaf |
| 32 | player_send_ui | int, int id, int kind, ptr data, int len | Any |
| 33 | player_plugin_message | int, int id, ptr utf8 channel, int channelLen, ptr byte data, int len | Any |
| 34 | up_plugin_message | void, int id, ptr utf8 channel, int channelLen, ptr byte data, int len | Server thread |
| 35 | player_scoreboard_ops | int, int id, ptr byte ops, int len | Any |
| 36 | player_inventory_read | int, int id, int container, ptr byte out, int cap | Any, leaf |
| 37 | player_inventory_write | int, int id, int container, int slot, ptr byte item, int len | Any |
| 38 | world_block_states | int, int world, ptr int positions, int count, ptr int out | Server thread, leaf |
| 39 | world_set_blocks | int, int world, ptr int records, int count, int flags | Any |
| 40 | world_info | int, int world, ptr long out | Any, leaf |
| 41 | world_set_info | int, int world, int field, long value | Any |
| 42 | world_loaded_chunks | int, int world, ptr long out, int cap | Any, leaf |
| 43 | registry_snapshot | int, ptr utf8 registry, int len, ptr byte out, int cap | Any, leaf |
| 44 | tag_snapshot | int, ptr utf8 registry, int len, ptr byte out, int cap | Any, leaf |
| 45 | next_entity_id | int | Any, leaf |
| 46 | tick_times | int, ptr long out, int cap | Any, leaf |
| 47 | request_shutdown | void, ptr json, int len | Any |
| 48 | account_lists | int, int list, ptr byte out, int cap | Any, leaf |
| 49 | account_list_edit | int, int list, int op, ptr byte record, int len | Any |

### Version 3 slots

| Slot | Name | Signature | Thread |
|---|---|---|---|
| 50 | up_event | int, int kind, ptr in, int len, ptr out, int cap | Server thread, or a worker for kinds 137, 153, 154, 310, 311, 317, 321, 335 to 341, 343 and 345 |
| 51 | player_menu | int, int id, int op, ptr data, int len | Any, done when it returns in the main window and else in the next player stage |

- up_event fires one game event. The input is a little endian payload, the result is a flags byte followed by event fields, under the buffer rule. Java keeps a result that did not fit for the retry, so listeners never run twice.
- player_menu op 0 opens a menu record, op 1 closes the open menu with a reason and a flag that is 1 when the client already knows, and without both it is a close by a plugin, op 2 sets one slot with an int slot and an item, op 3 opens a work station with a code from 200 to 207, a title, a position and a reach flag, op 4 opens a merchant, op 5 sets a window property, op 6 opens the menu of a block for a view, op 7 sets a slot of the open menu, op 8 sets a typed field of it, op 9 replaces the offers of an open merchant, op 10 names the view the next menu opens for, op 11 shows a menu that a plugin runs, op 12 sends the open menu again, op 13 sets a slot of the crafting grid in the own inventory, op 14 opens the menu of a vehicle, mount or trader by its entity id with a title or empty text for its own title, and op 15 gives the open menu a new title. The record of op 0 starts with the long key of shared slots or 0 for slots that belong to this menu only.
- Built menu views use ops 6 to 10. Op 6 opens the menu of the block at x, y, z with a reach flag, a single flag that keeps one half of a double chest, and a title. Op 10 sends a view token before an open, and the next menu that opens carries it.
- Op 11 shows a menu a plugin runs, with its window id, a flag that is 1 when the plugin looks after the items once the menu closes, and a menu record. The client got the screen from the plugin, so no open event and no open packet follow. Op 12 sends a menu to the client again.
- Ops 7 to 9, 12 and 15 start with a target, the window id or minus the token of a menu still opening. Op 7 sets an own slot with an int slot and an item, op 8 sets a typed field, and op 9 replaces the merchant level, experience and offers.
- Op 8 fields are 1 repair item count, 2 repair cost, 3 maximum repair cost, 4 bypass of the enchantment level limit, 5 and 6 beacon primary and secondary effect, 7 a data slot with its index, 8 a crafter slot with its disabled flag, 9 the enchanting seed, 10 the three enchanting offers as key, level and cost, and 11 the lectern page.
- The exact field order of every sub op is in the kind constants next to its handler, in host_level.rs, plugin_player.rs, plugin_client.rs, plugin_stats.rs, plugin_items.rs and plugin_server.rs.

### Version 5 slots

| Slot | Name | Signature | Thread |
|---|---|---|---|
| 53 | up_channel_open | int, long conn, ptr remote, int remoteLen, ptr local, int localLen | Network |
| 54 | up_channel_frames | void, long conn, int direction, ptr frames, int len | Network |
| 55 | up_channel_event | void, long conn, int kind, long value | Network |
| 56 | channel_emit | int, long conn, int kind, long value, ptr data, int len | Netty event loop |

- Rust offers each new connection to Java before the handshake. Java answers 1 when a plugin added handlers. Unhooked connections never reach Java again.
- Frame batches are frames with a little endian u32 length in front, one upcall per read or flush.
- Event kinds are 0 close, 1 compression with the threshold or minus one, and 2 encryption.
- up_channel_event kind 3 marks the start of play. Kind 4 says that the next packet from the client confirms the encryption. Java then puts the vanilla decrypt and encrypt handlers into the pipeline together with that packet.
- Java emits kind 7 once every handler is done with a batch of up_channel_frames. Rust measures from it how far the plugins are behind. The next bytes of a connection wait in Rust while the handlers still have 512 KB of it, or 32 KB once they have 64 MB of all connections. After 10 seconds of waiting they get the bytes anyway.
- Java emits kind 10 with the number of batches from the client the handlers finished since the last time, once these are 256 batches or 64 KB. A batch from a client ends after 256 KB. Rust reads nothing more of a client while the handlers have 512 KB of it, where every batch counts 256 bytes more.
- Emit kinds are 0 opened with value 1 when hooked, 1 to server, 2 to client, 3 compression, 4 encryption, 5 closed, 6 fault with the cause text, 7 done with the batches the value counts, 8 what a plugin settled about the login, 9 the key of a plugin for one direction and 10 done with the batches from the client the value counts.
- Emit kind 8 has two frames, the address of the player as the IP bytes and the port, and the profile in its network form. Either may be empty. Value bit 1 lets the player in without an account check, and bit 2 allows names that clients cannot type. Rust ignores it once the first login packet arrived.
- Emit kind 9 has two frames of 16 bytes, the AES key and the first register of the CFB8 cipher. Value 0 is what the client sends and 1 what it gets. The key counts from the next packet on. When a plugin sent the key request, Rust reads nothing after the packet that confirms the encryption until the key for value 0 arrives. Rust ends the connection over a key of another length, a second key for a direction and a key after the login.

### Version 4 slots

| Slot | Name | Signature | Thread |
|---|---|---|---|
| 52 | host_call | int, int op, int world, ptr in, int len, ptr out, int cap | Server thread |

host_call follows the buffer rule. Rust keeps an answer that did not fit for the next call of the thread, so the retry with the same op, world and input does not run the op again. A negative result is an error, minus one for unknown or bad input, minus two for not now and minus three for an unloaded world.

| Op | Call | Input | Output |
|---|---|---|---|
| 1 | Rule get | name | value text |
| 2 | Rule set | name, value | none |
| 3 | Rule list | none | name and kind per rule, 0 bool or 1 int |
| 4 | Border get | none | center x, center z, size, target size, resize ticks, damage, safe zone, warning blocks, warning ticks |
| 5 | Border set | field, a, b | none |
| 6 | Container read | x, y, z, how 0 look, 1 contents, 2 empty check, 3 one slot or 4 every slot, slot number | kind, count, items |
| 7 | Container slot set | x, y, z, slot, item | none |
| 8 | Block drops | x, y, z, tool, then the id of the entity that breaks it or minus one | count, items |
| 9 | Break block | x, y, z, tool, flags: bit 0 effect, 1 experience, 2 effect without drops, 3 uses the tool | 1 when it broke and dropped |
| 10 | World list | none | per world id, name, key, environment, loaded, min y, height, logical height, sea level, seed, structures, hardcore, world type, folder, flags and the unique id as two longs |
| 11 | Player world | player, or minus one for every player | world index, or a count and the player and world index of each |
| 12 | Player travel | player, x, y, z, yaw, pitch, then optionally an int with the relative flags of the position packet | none, the target world is the world argument and may be the world the player is in |
| 13 | Item meta get | item | meta record |
| 14 | Item meta set | item, meta record | item |
| 15 | Mob list | none, or the corners of a box as six doubles | count, then one mob record each. With a box first a count of players with an id and 1 when the player surely touches it, then a count of the entities that touch it and the dragons with a mob record and 1 when it touches |
| 16 | Mob get | entity id, or minus one and the unique id | mob record |
| 17 | Mob write | entity id, kind, payload | none, applied in the main window or at once to the entity the running event is about |
| 18 | Block sound | state id | volume, pitch, then break, step, place, hit and fall sound names |
| 19 | Block shape | state id | count, then six doubles per collision box |
| 20 | Block entity get | x, y, z | kind, network NBT |
| 21 | Block entity set | x, y, z, kind, network NBT | none |
| 22 | Mob spawn | type, x, y, z, network NBT or no bytes, spawn reason name, optional flags 1 for random looks, 2 to wait until a plugin adds it and 4 for saved data, yaw and pitch | mob record of the new entity |
| 23 | Block entity list | chunk x, chunk z | x, y, z, kind and NBT per block entity |
| 24 | Biome get | positions, or minus one and a chunk x and z | biome ids, or the min y, the height and the block biomes of the chunk as runs of a length and a biome |
| 25 | Biome set | one biome per block | none, queued |
| 26 | Table | 0 biomes or 1 block entity blocks | biome names in network order, or blocks with their block entity type |
| 27 | Mob data | entity id, optional 1 for players and entities that are never saved | type and saved NBT with riders nested, main window only |
| 28 | Light get | chunk x, chunk z, optional mode 1, or mode 2 with block positions | sky and block light nibbles, with 1 the four heightmaps, with 2 the sky darkening then sky and block light per block |
| 30 | Player channel | entity id | pipeline id, 0 when nothing hooked the connection |
| 31 | World create | name, environment, seed, world type, generator settings, structures, hardcore, flags 1 chunk generator, 2 biome provider, 4 provider reads climate | world record and 1 when Java must set the spawn, minus 4 when it cannot be created |
| 32 | World unload | world, save flag or 2 to only ask | none, minus 5 while players are there, minus 2 while game code that waits for the plugin works in the world |
| 35 | Spawner | kind 0 with spawner xyz and player range for isActivated, 1 with spawner xyz and its data as network NBT for resetTimer, 2 with an item for setSpawnedItem | 0 the activated flag, 1 the new data with the block event queued, 2 the item as network NBT |
| 40 | Chat deliver | chat ticket, result | none |
| 41 | Quit reason | player | reason |
| 42 | Vanilla command | sender, minus one for the console or minus two for RCON, command | result |
| 43 | Sound | sound, position or entity, volume, pitch | none |
| 44 | Particle | particle, position, counts | none |
| 45 | Fake blocks | player, positions and states | none |
| 46 | Connection | player, sub op | transferred flag, transfer, store or request cookie, poll answers, back to configuration |
| 47 | Entity | entity id, sub op | effects, attributes and modifiers, damage, velocity, the last movement and scoreboard tags. Damage is the amount, the attacker, the damage type, flags with 1 to end the life without a hit and 2 when the plugin class of the entity knows of it, then a Bukkit cause or an empty text and the entity that deals the hit. Modifier add takes an optional trailing 1 for transient. Effect add answers 1 when the entity took the effect |
| 48 | Player data | player, sub op | persistent data, recipe discovery, advancement progress |
| 49 | Recipe | sub op | add, remove, get, list, clear and reset plugin recipes, and kind 8 for brewing mixes. Sub op 6 takes the last generation the caller knows and gives the current one. When they differ, 1 for a game without its own recipes and the changed recipes follow, each as id and JSON with an empty text for a removed one |
| 50 | Command tree | player or minus one, labels or the finished list, plugin command nodes | none, the nodes join the client command tree |
| 51 | Signed | player, argument name | the verified signed argument |
| 53 | Vanilla commands | none | per root its label, gate 0 level, 1 permission, 2 open or 3 command of a Rust plugin, the level, the permission and the description |
| 60 | Generator | sub op 0 upcall address, 1 spawn, 2 attach to a world, 3 vanilla biome, 4 load up to 16 chunks, 5 populators on or off, 6 region read, 7 region write, 8 tree with an optional capture flag, 9 block biomes read and 10 block biomes write of a lent chunk slot, 11 tick with a fluid flag, block and state, 12 a call waits for the Server thread | spawn, biome, region data, block biome runs or none |
| 61 | Raids | world, sub op 0 list, 1 omen, 2 waves, 3 the boss bar with the raid, a property name, a write flag and the value | raid records, sub op 3 answers the property value |
| 70 | Remote console | sub op 0 state, 1 output text | 1 and the client address while an RCON command runs, or 0 |
| 71 | Player entity | player, sub op 0 read a record of 47 longs, 1 write a field, 2 and 3 custom name, 4 and 5 cooldowns, 6 to 9 respawn and death spots with yaw and pitch, 10 action where 23 respawns a dead player, 24 sends the open menu again and 25 sends what a client forgets in a respawn with 0 for the health, 1 for the inventory and the health, 2 for the time, weather and border or 3 for the abilities, 11 firework, 12 to 14 passengers, trackers and sent chunks, 15 and 16 waypoint, 17 to 19 shoulders | the record or the answer. A flags write takes the bit shifted left once plus the on bit |
| 72 | Player client | player, sub op 0 to 22, where 21 shows a part of a border with 0 size, 1 size change, 2 center, 3 warning time and 4 warning distance, and 22 points the compass to a world, a block, a yaw and a pitch | none, sent at once from any thread |
| 73 | Statistic | sub op, 0 with an entity id or 1 with a UUID, type key, value key, amount | the value |
| 74 | Offline player | sub op, UUID | 0 and 1 read and write persistent data, 2 saved spots with yaw and pitch, 3 the first join and the last time seen, and 4 every player with saved data. Reads work from any thread |
| 75 | Item | sub op 0 facts, 1 damage, 2 enchant, 3 and 4 to and from JSON, 5 modify, 6 craft, 7 saved form, 8 potion, 9 to 14 Paper data components, 15 the saved form of a stack with each component as NBT, 16 the ticks it can be used for, 18 NBT text as JSON, 19 the saved fields of a block entity that item components describe, 20 the components an item needs to hold a block entity and the fields they leave out, 21 NBT from its text, 17 enchanting table offers from an item, a seed, a bookshelf count and a row count | for each row the cost, the enchantment name and the level, a row without an offer has cost 0 and an empty name |
| 76 | Server | sub op 0 and 1 tick manager get and set, 2 resources, 3 and 4 advancement load and remove, 5 to 9 map create, get, set, render and explorer map with the world, x, z and the marker, 10 and 11 item frame maps and merchant uses, 12 entity type facts from a registry name, 13 damage type facts from a registry name, 14 map get that also shares the map, 15 sync of shared maps with the map id, flags 1 for pixels the server must send and 2 to save, and the changed rectangle of each, 16 settings with a field and a value, where the field is -1 to only read, 0 player limit, 1 whitelist, 2 enforced whitelist, 3 whitelist reload, 4 spawn protection, 5 idle timeout, 6 seconds until an empty server pauses, 7 default game mode, 8 automatic save, 9 saves every player, 10 keeps an empty server running and 11 the respawn world, 17 the data of a registry entry from the registry and the key, 18 the English text of a translation key, 19 the facts of every block state, 20 keeps block changes together with 1 and lets them go with 0 and an entity id to forget or minus one, 21 shared slots of a plugin inventory, 22 the place beside a respawn point from the world name, the block, yaw, pitch and the forced flag, 23 the scoreboard of the server with the modes described under Scoreboards, 24 the rules of loot containers that fill again, 25 the state of the running server, 26 the server list message with 0 and legacy text to keep or 1 and JSON to show, 27 the server name and plugins the query port tells, 28 the work of bootstrappers with the modes described under Registries and tags, 29 the plugin channels the server hears with zero characters between them, 30 the saved data of a world with 0, the key and the name for its unique id, 1 and the world for its plugin data, or 2, the world and the plugin data to save, 31 an entity that waits with 0 to add it, 1 to drop it or 2 to ask if it waits, its id and to add it the world, the spawn reason and 1 with a place or 0, 32 stores a map with its id, world, center, scale, tracking flag, unlimited flag and locked flag, 33 raises the number of the newest map, 34 draws on a map with its id, x, y, width, height and the colors | sub op 12 answers a found flag, the spawn category, a living flag and each default attribute as name, base and final value, sub op 13 answers a found flag, the damage effect, the scaling, the death message type and the exhaustion, sub op 15 answers for each map a found flag, the scale, the locked flag, the colors when the server drew, and the viewers when they changed, sub op 16 answers the player limit, the whitelist flag and the enforced whitelist flag, sub op 17 answers JSON or an empty text, sub op 18 answers a found flag and the text, sub op 19 answers 64 map colors, the state count and an int for each state with the support of each face for full, center and rigid in bits 0 to 17, occlusion in bit 18, random ticks in bit 19, light in bits 20 to 23 and the map color from bit 24, sub op 22 answers 0 or 1 with x, y, z, yaw and pitch, sub op 24 answers the refill flag, the once per player flag and the milliseconds until a player may loot again or -1, sub op 25 answers the paused flag, the spawn protection, the idle timeout, the pause seconds, the default game mode, the automatic save flag, the respawn world and the server list message as JSON, sub op 30 answers two longs of the unique id or the plugin data as named NBT, sub op 31 answers 1 when it waited, sub op 32 answers 1 when the id is valid, sub op 33 answers the number of the newest map, sub op 34 answers 1 when a pixel changed |
| 85 | Block facts | none, no world | per block its name, hardness, resistance, friction, speed and jump factors as float bits, flags, push reaction, instrument, item key and translation key. Flags are 1 flammable, 2 burnable, 4 gravity, 8 interactable, 16 collision, 32 occluding and 64 needs a tool |
| 86 | Block query | kind 0 power, 1 break speed, 2 can place, 3 tool from a state, an item and a flag that counts enchantments, 4 suffocating, 5 climate with an optional biome and sea level that stand in for the stored biome, 6 fluid, 7 whether a tick waits from a state and a flag for its fluid | the answer, for a tool whether it gets drops and its speed, for climate the biome, temperature and downfall |
| 87 | Block act | kind 0 bone meal, 1 tick, 2 random tick, 3 fluid tick, 4 tree with name, seed and capture flag | the answer, queued outside the main window |
| 88 | World act | kind 0 lightning, 1 explosion, 2 level event, 3 game event, 4 lightning rod, 5 lightning target, 6 neighbor change, 7 shape change, 8 scheduled tick, 9 block event. Kinds 6 to 9 take a block, a state and six numbers and run in the main window only. The first number of kind 6 is 0 for the blocks around, 1 for one block and 2 for one block without an event. A block event takes its kind and value as the first two | a mob record for lightning, else the answer |
| 89 | Chunk | kinds 0 to 16 for forced chunks, plugin tickets, unload that answers 0 and waits while game code waits for the plugin, load with flags 1 to generate and 2 to keep it for 600 ticks, inhabited time, load level, persistent data, generation state, sending a chunk again and letting a kept chunk go | the answer |
| 90 | Locate | kind 0 structures, 1 structure type, 2 biome, 3 POI | positions |
| 91 | World settings | kind 0 spawn limits, 1 set them, 2 save, 3 hardcore, 4 a clock by its index, 5 set a clock with its index, 0 ticks, 1 pause or 2 rate and the value, 6 weather timers, 7 set a timer with 0 clear, 1 rain or 2 thunder and the ticks, 8 block entity counts, 9 and 10 automatic save of one world | the answer, for 4 the ticks, whether it is paused and the rate bits, for 6 the clear, rain and thunder timers, for 8 all block entities of loaded chunks and those that tick |
| 100 | Paper info | sub op 0 mob caps, 1 chunk info, 2 fixlight with player and radius, 3 updates | counts per category, chunk counts, relit chunks, or for updates 0 development, 1 unknown, 2 newest or 3 behind with the line to show and the download page |
| 105 | Mob state | entity id, key, 0 get or 1 set with a value | the value |
| 121 | Entity read | entity id | a record of 60 longs, the first 44 laid out like the op 71 player record |
| 122 | Entity write | entity id, field, value | none, queued outside the main window |
| 123 | Entity action | entity id, kind, then the op 71 action format, with kinds 23 to 37 for entities. Kind 34 takes the bits of what the plugin class of the entity answers in event 347, 35 walks straight to a place with a speed or steps aside when it has only two numbers for forward and left, 36 jumps and 37 shoots at the entity id with a power as a mob of the type does. The attack of kind 4 takes a trailing 1 when that plugin class knows of the strike | the answer |
| 124 | Entity query | entity id, kinds 0 to 12. Kind 12 answers the entity that hurt a mob last with the tick. Kind 11 does what the parent of a plugin class does while event 347 asks about the entity. It takes 1 hurt, 2 die or 4 kill, the amount, and a damage type or an empty text for the same hit, then the attacker and the entity that deals the hit | the answer |
| 125 | Mob action | entity id, action name, arguments | the answer |
| 126 | Mob offers | entity id, sub op get or set, merchant recipes | the recipes |
| 127 | Mob items | entity id, sub op get or set, container slots | the slots |
| 129 | Thing state | entity id, key, 0 get or 1 set with a value typed like op 105 | the value. Writes outside the main window are queued |
| 130 | Thing items | entity id, sub op 0 get, 1 set or 2 get after its loot rolled, container slots for minecarts and boats | the slots |
| 136 | World more | kind 0 and 1 void damage get and set, 2 and 3 view, simulation and send distances get and set, 4 structures in a chunk, 5 structure at a block, 6 legacy data table, 7 block shapes | the answer |
| 137 | Dragon fight | kinds 0 to 10 for the boss bar, portal, respawn phase, crystals and the killed flags | the answer |
| 138 | Structure templates | kinds 0 to 9 to load, save, register, create, place and fill from the world | the template or none |
| 139 | Combat and effects | kind 0 entity bytes, 1 to 4 the combat tracker, 5 to 7 post effects, 8 parses SNBT | the answer |
| 140 | Mob goals | sub ops 0 to 5 list, remove and add goals, where 32 in the flags of a new goal ticks it in every tick and 64 keeps others from stopping it; 6 calls a vanilla goal with mob id, goal uid and 0 use, 1 stay, 2 start, 3 stop or 4 tick | the goals, or 0 or 1 for 6, minus one for an unknown goal |
| 141 | Data packs | sub ops 0 list, 1 enable or disable with the pack id and a flag, 2 rescan the datapacks folder | the packs |
| 142 | Brewing | sub op 0 resets plugin brewing mixes | none |
| 143 | Player link | sub op 0 and 1 the player profile, 2 the PROXY header address | the answer |
| 161 | Player pipeline | player, sub op 0 state, 1 start routing, 2 lower the priority of the calling thread | for 0 the channel id, hooked flag, compression threshold or minus one and encryption flag; for 1 minus two when the link cannot be hooked |
| 162 | Registry data | 1 to get the frames too, else 0 | the registry generation, then the frames as a count and the registry data and tags packets |
| 163 | Java memory | the memory figures of the JVM | none |
| 164 | Entity data | player | the set entity data packet a client that starts to see the player gets |
| 165 | Packets wait | none | none, Rust then runs up_run_tasks with a negative tick before the next tick. Questions of other threads use it too |
| 168 | Sections | sub op 0 reads a chunk, given as x and z. 1 writes a count of sections, each as chunk x, chunk z, section y and the blocks the plugin saw and made. 2 asks for a count of chunks, each as x, z and 1 to load it. Blocks have the network form of a section, for 1 as byte arrays | for 0 a count and the blocks of each section, minus three when the chunk is not loaded; for 2 an int per chunk, 1 when it is loaded |
| 169 | Packet service | sub op 0 lists the packets, 1 sets the packets that Java listeners want with the state from 0 for handshake to 4 for play, 1 for clientbound or 0, a count and the ids, 2 sends one clientbound play packet past the listeners with the player, then its id and body as bytes | for 0 a count of lists, each with the state, the direction, a count and the names by id; minus one when an id is not valid |
| 170 | Metrics | sub op 0 tick rate, 1 phases, 2 tiles, 3 Server thread, 4 tick times, then the window as 100, 200, 1,200, 6,000 or 18,000 ticks and for 2 the most tiles to answer | for 0 the rate; for 1 mean, longest and work in milliseconds for each of the eight phases; for 2 a count, then world, tile x and z, mean, longest and active ticks each; for 3 busy milliseconds per tick, handoffs per tick and the mean wait of one in microseconds; for 4 a count and the milliseconds as floats |
| 171 | Block batch | sub op 0 submits a batch with its id as a long, 1 for neighbor updates or 0, the light as 0 at once, 1 later or 2 never, then the writes to the end: a block as its state, x, y and z, a box as its state with every bit turned and two corners. 1 takes the finished batches. Sub op 0 works on any thread | for 0 minus one when the world is closed; for 1 a count of at most 64, then id, first tick, ticks, requested, changed and skipped blocks and nanoseconds each |
| 172 | Snapshots | sub op 0 the tick published last, 1 an entity by its UUID as two longs, 2 every player, 3 queues a capture of the world with an id as a long, 1 for its entities or 0, and a count of chunk boxes as their lowest and highest x and z. 4 takes the ids of finished captures. 5 reads the world of a capture by its id, 6 a chunk by the id and an index, 7 drops the capture. Works on any thread | for 0 the tick; for 1 and 2 the tick and a count of entity records, minus two while no copy exists and the caller is not the Server thread; for 3 minus one when the world is closed; for 4 a count of at most 256 and the ids; for 5 whether the world was open, tick, time, weather bits, chunk count and the entity records with their count; for 6 the chunk as described below |
| 173 | Log line | level, name of the Java thread, text | none |
| 174 | Tiles and threads | sub op 0 asks about the calling thread, 1 asks for one run of the tile tasks, 2 reads what a tile holds and 5 its mean time, both given as x and z, 3 lists the tiles of the world that ticked last, 4 copies what every tile holds for other threads. Works on any thread | for 0 the phase or minus one, 1 on a network thread or 0, then the world the thread may touch and the tile x and z when it borrows a tile; for 2 whether it ticked, then chunks, entities and players; for 3 a count, then x and z each; for 5 milliseconds per tick; for 2 and 3 minus two while there is no copy of this tick and the caller is not the Server thread |
| 181 | Join and quit message | sub op 0 with the player asks what Rust plugins made of it, 1 with the player tells the final one as 1 when hidden or 2 with JSON | for 0 the message as 0 when nobody changed it, 1 when hidden or 2 with JSON, then 1 when Rust wants to hear the final one |
| 160 | Send frames | player, a key or 0, count, then each packet as its id and body, at most 4098. Count minus one sends the frames kept under the key | none, minus one and nothing sent when an id is not a clientbound play packet or starts configuration, minus four when no frames are kept under the key |
| 167 | Configuring connection | connection, sub op 0 packs, links or report details as their UI kind and record, 1 transfer with host and port, 2 store cookie with key and bytes, 3 ask for a cookie, 4 kick with JSON, 5 plugin message with channel and bytes, 6 clear chat, 7 join again after coming back from the game, 8 a dialog with 0 to close it, 1 and a key or 2 and NBT | 1 when the connection was still there |
| 166 | Forget frames | none | none, drops the frames kept by op 160, called once per tick |
| 145 | Profile cache | sub op 0 by name, 1 by UUID as two longs, 2 list, 3 former name of a UUID. Never blocks | found flag, then the name and UUID, or the former name, which is dropped once read; a list is most recent first |
| 146 | Profile lookup | name | found flag, name and UUID. Looks the name up at Mojang in online mode and may block the caller |
| 147 | Profile fetch | UUID as two longs | found flag, then name, UUID, a count and per property its name, value, signature flag and signature. Fetches signed textures from the session server, may block the caller, and caches the account |
| 148 | Menu view | player | window, view token, menu code, title JSON, what stands behind the menu as mode 0 nothing, 1 a block with its items, 2 a block with a state, 3 an entity with its id as x, 4 the ender chest with the block it opened from or 5 a block without a state, then x, y, z unless the mode is 0, merchant id, data slots, typed ints and typed texts |
| 149 | Loot | table, then mode 0 roll, 1 place, 2 context keys, 3 draw or 4 known with its fields below | by mode |
| 151 | Block entity action | kind, xyz, argument, then the fields of the kind below | by kind |
| 152 | Sight | sub op 0 entity and player, 1 entity, 2 entity and 1 visible by default, 3 entity, player, 1 visible, 1 listed in the tab list and the plugin name, 4 player | 0 and 1 whether it is seen, 2 the players that now see it differently, 3 whether that changed, 4 the entities plugins hid |

- An entity record of op 172 is its id, UUID, type name and world, then position and velocity as doubles, yaw and pitch as floats, health as a double or NaN and the flags 1 on ground, 2 sneaking, 4 sprinting, 8 invisible and 16 player. A player goes on with name, game mode, ping, food, 1 when flying, held slot and view distance.
- A chunk of op 172 is its x, z and section count. Each section follows as the bits of an entry, a count and the palette, and a count and the packed longs. Without a palette the entries are block states. Then come sky and block light of each section as bytes, where one byte stands for a whole even layer, 256 heights of the motion blocking map, the lowest y, the height, and the biomes as a count of runs with their length and biome.
- Op 151 does at once what a block entity method of the API does at once. In the main window the block and block entity writes plugins queued land first, so an action sees them. Outside it an action is queued and answers as if it worked, kinds 7, 12 and 13 answer with nothing made, and kinds 1 and 16 fail with minus two.
- Op 151 kinds with their argument and answer:
  - 0 rings a bell from the face of the argument in the order down, up, north, south, west, east, or minus one for its own facing, and answers whether it rang;
  - 1 answers the ticks a bell has shaken, minus one at rest;
  - 2 opens the lid of a container for 1 and closes it for 0, like one more viewer, and 3 answers whether a plugin holds it open;
  - 4 starts the song of a jukebox for 0, stops it for 1, ejects the disc for 2 and puts the saved disc in again for 3, and 5 answers whether a song plays;
  - 6 dispenses for 0 and drops for 1, and answers whether the block was a dispenser or dropper;
  - 7 lets all bees out of a hive and answers a count and their entity ids, and 8 answers whether smoke calms them;
  - 9 blooms a catalyst with the charge of the argument at a second xyz;
  - 10 lets a shrieker answer the player with the entity id of the argument;
  - 11 ties the creaking with the UUID behind it to a heart for 1 and clears it for 0, 12 spawns one and answers a flag and its UUID, and 13 spreads resin and answers a flag and xyz;
  - 14 wobbles a decorated pot, 0 positive and 1 negative;
  - 15 pulses a lectern like a turned page;
  - 16 answers a flag and the UUID of who may edit a sign, and 17 sets it from the UUID behind it for 1 and clears it for 0;
  - 18 has only the id of a trial spawner config after the kind and answers the config of the registry as network NBT.

- Loot mode 0 rolls the table. The input is the address of a draw stub or 0, origin flag and xyz, then this, attacking, direct attacking, last damage player, target and interacting entity, damage flag with type, causing and direct entity, luck, tool flag and item, block state id or minus one, block entity flag with type, NBT and position, explosion radius flag and value, enchantment level flag and value, enchantment active as minus one, 0 or 1, and the additional cost flag. An entity is its id with its type after it, or minus one alone. The output is a count and the stacks, empty ones included.
- Loot mode 1 spreads stacks over free slots. The input is the stub address, a count and the free slots, then a count and the stacks. The output is a count, then a slot and a stack each.
- Loot mode 2 answers the name of the context key set of the table, then the required and the allowed keys, each list after its count. It fails with minus three when the build has no extracted sets.
- Loot mode 3 draws from the random of a running container fill. The input is the fill number of the LootGenerate event or 0 for the random of the table, a draw kind and a long. The output is one long. It fails once the fill is over.
- Loot mode 4 answers 1 when the table exists and 0 otherwise.
- Draw kinds are 0 int below a bound, 1 float, 2 boolean, 3 int, 4 long, 5 double, 6 gaussian and 7 set seed. Floats and doubles travel as their bits.
- The draw stub is one Java upcall that takes a draw kind from 0 to 2 and an int bound and returns a long. Rust asks it for every draw of a roll with a plugin random, so that random moves exactly as in Paper. Rolls without a plugin random never call it. An exception of the random is kept and thrown after the roll.

- A mob record is id, type, uuid, world, position, velocity, yaw, pitch, health, max health, flags, target id, ticks lived, fire ticks, custom name JSON and the equipment items. Flags are 1 alive, 2 no AI, 4 name visible, 8 baby, 16 on ground, 32 living, 64 joining and 128 gone.
- Op 105 values are a kind then the payload: 0 none, 1 long, 2 double bits as a long, 3 string. Booleans are 0 or 1, owners UUID strings, carried blocks state ids, and poses "x,y,z" in degrees. Reads work wherever the Server thread runs plugin code and fail with minus two on other threads. Writes outside the main window are queued.
- Op 105, 125 and 129 key and action names are in the key tables of host_species_table.rs, host_species_act.rs and plugin_things.rs.
- Op 105 keys:
  - every mob: glowing, invisible, silent, gravity, invulnerable, fire_ticks, freeze_ticks, fall_distance, spawn_reason, from_spawner, origin, persistent, vehicle, passengers, leash_holder, shooter, ride, unride, eject, leave;
  - creepers and sheep: powered, ignited, fuse_ticks, max_fuse, explosion_radius, sheared, wool_color;
  - tameable mobs: tamed, owner, sitting, collar_color, interested, angry;
  - horses: horse_variant as color plus style shifted left 8, domestication, jump_strength;
  - villagers: profession, villager_type, villager_level, villager_xp;
  - endermen and armor stands: carried_block, screaming, stared_at, stand_flags, pose_head, pose_body, pose_left_arm, pose_right_arm, pose_left_leg, pose_right_leg, and can_move, which is not saved, like Paper;
  - slimes and golems: size, player_created.
  - mannequins: profile as JSON, description as component JSON with empty meaning hidden, main_hand, skin_parts;
  - withers: bar_title, bar_color, bar_style, bar_flags, bar_progress, bar_visible, bar_players, bar_add, bar_remove, bar_clear.
- Mob write kinds are 0 health, 1 target, 2 equipment slot, 3 remove, 4 teleport with the relative flags of the position packet, 5 name, 6 AI, 7 velocity and 8 age. Equipment slots are 0 main hand, 1 off hand, 2 feet, 3 legs, 4 chest, 5 head, 6 body and 7 saddle. An equipment write may end with 1 to change the slot without its sound or 2 to edit what stands in it.
- The item meta record ends with raw components as key and network NBT pairs. Persistent data lives in custom_data under PublicBukkitValues.
- Border fields for op 5 are 0 center, 1 size, 2 resize with the ticks in b, 3 damage, 4 safe zone, 5 warning blocks and 6 warning ticks.
- World indexes are 0 for the overworld, 1 for the Nether and 2 for the End. Data pack and plugin worlds get higher indexes. Border calls use the world argument, since each dimension has its own border.
- Entity reads see queued writes and mobs spawned this tick. Player persistent data is saved as BukkitValues in the player file.
- Plugin recipes survive data pack reloads, and player recipe books keep them.
- A plugin recipe ingredient may be {"magnetite:exact": [hex item stacks]}, which matches the full item without its count, or {"magnetite:predicate": id, "magnetite:exact": [example]}, which Java decides through event 59. In recipe descriptions, an ingredient count of minus n is followed by n item byte arrays, and i32 MIN marks a predicate followed by its id and example item. The next number after it marks an item tag followed by its name, the count and the items in tag order. Kind 7 is a special recipe that Rust finds by its id, which {"magnetite:known": id} adds back.
- Smithing recipes may set "magnetite:copy_components": false, and their descriptions end with the copy flag.
- Players save only permanent attribute modifiers, with changed bases, under attributes. Bases survive death and modifiers do not.
- Block entity set only applies data whose type matches the block, like vanilla.
- Bulk plugin writes create and remove block entities the way vanilla does when a block changes. Edits over 4096 changes relight chunk by chunk over the next ticks.
- In world_set_blocks, flag bit 1 asks for physics and flag bit 2 for the vanilla update flags from bit 8 up. Those writes run through the vanilla update rules in the main window.
- The registry snapshot named magnetite:block_properties lists each block in registry order with its properties and their values in state id order.

- Leaf downcalls are bound with the critical linker option. They never block for long and never call into Java. They never wait on plugin generation either: a block read in a chunk that is not generated yet returns minus 2, and Java loads it through op 60.

## Plugin generators

Worldgen workers call one Java upcall stub with the signature int op, world, x, z, ptr a, int a length, ptr b, int b length.

| Op | Use |
|---|---|
| 0 | Plan, the vanilla stages the generator keeps. Bit 16 asks for chunk generation mob spawns |
| 1 | Terrain steps: noise, surface, bedrock and caves |
| 2 | Populators over a limited region |
| 3 | Chunk biomes |
| 4 | Biome list |
| 5 | Base height |
| 6 | Biome at a point |
| 7 | Structures for one chunk |
| 8 | Runs waiting calls of region entities on the Server thread. x is the longest time in microseconds, the answer is 1 when more wait |

- Terrain passes the block states and a meta array of steps, min y and height. Populate passes nine state pointers and a meta array of min y and height.
- While op 1 or 2 runs, generator sub ops 9 and 10 read and write the block biomes of the lent chunks as runs in block order, slot 0 for terrain and 0 to 8 for populate.
- Some calls about entities of a limited region need the game. The worker queues the call in Java, sends generator sub op 12 and waits up to 30 seconds. The Server thread answers with op 8 in the main window, between ticks, and while it waits for a chunk or for a pipeline to stop. Both ops are optional: a side that does not know them returns minus 1, and the plugin gets an exception.
- While op 8 runs, the Server thread loads no chunks, because the worker that would make one may be the one that waits.
- Writes marked deferred below land before the call returns while plugin code runs on its own in the main window, such as a task, a command or an enable. Inside an event handler they land when the game code that fired the event goes on. From other threads they land in the commit phase and again at the end of the main window. Reads see pending writes.

## Return codes

| Code | Meaning |
|---|---|
| 0 | Success |
| -1 | The player, world, list or registry is unknown or gone, or the call failed in Rust |
| -2 | Not now, or the field is not writable. Java falls back |

## Buffer rule

String and byte results use one rule. The call writes at most cap bytes and returns the full length. When that is larger than cap, the caller retries with a buffer of that size. Upcalls that run plugin code and host calls keep a too large answer, so a retry with the same input runs nothing twice.

- Byte buffers are little endian. A text inside a buffer is an int length followed by UTF-8 bytes.
- The login upcalls return 0 to allow. A denial returns the reason length plus one, with the reason as JSON in out under the buffer rule.

## Event flags

| Kind | Event | Set by |
|---|---|---|
| 0 | Join | Always, Java tracks players through it |
| 1 | Quit | Always |
| 2 | Move | Listeners |
| 3 | Chat | Listeners |
| 4 | Command | Listeners or any plugin command |
| 5 | PreLogin | AsyncPlayerPreLoginEvent listeners. Rust reads the flag of event 311 instead |
| 6 | Login | PlayerLoginEvent listeners |
| 7 | TabComplete | AsyncTabCompleteEvent or TabCompleteEvent listeners, or a plugin command with a completer |
| 8 | PluginMessage | Any registered incoming plugin channel |

| Bit | Meaning |
|---|---|
| 1 | Some listener exists |
| 2 | A legacy plugin listens |
| 4 | Some listener can change the result |

Rust skips building an event when its byte is zero. When the join or quit byte is set, Java owns the join and quit broadcast. Rust allocates 512 flag bytes. Kinds 16 and up are game events sent through up_event.

## Game events

Events fire on the Server thread. In the player, world and entity stages of every world the worker lends its tile lease to the Server thread while it waits, and in the main window they run directly. In the result, flag bit 1 means cancelled.

While a lent event runs, Java reads the blocks and entities of that lease at once. A read of anything else first stops every other tile, until the event ends. A tile that does not stop within 100 ms makes the read fail with minus two.

The entity a damage or death event is about is lent as well, so writes to it land before the game goes on. Blocks a listener changes read back at once and land when the event ends.

A hit source is the attacker, the entity that dealt the hit, the damage type, the entity only the event names, a Bukkit cause or an empty text, the block and the place. Each entity is an id or minus one, a type and x, y, z, with an empty type when only the id is known. The block is 0 for none, 1 for a block that stands or 2 for one that is gone, then the world, then x, y, z unless it is 0, then the old block state for 2. The place is a flag and x, y, z when the flag is 1.

A death body is the health of a revived victim as a double, a flag for the death sound, the sound key or an empty text, the sound category or minus one, the volume and pitch as doubles, the experience, the number of drops and each drop. Both death events carry one and answer with one. Bit 1 of the answer saves the victim.

Hit damage is the damage before anything reduced it, a critical flag and the flags of the victim, which are 0 for a victim that only loses what it takes. A living victim has flag 1, flag 2 while a former hit still guards it, 4 when cold hurts it more, 8 when the helmet takes the hit, 16 when it may block and 32 when its armor counts. Then follow the resistance level, ten doubles and the shields. The doubles are the damage of the former hit, the freezing factor, the helmet factor, armor, toughness, the scale and shift of the armor, protection, the magic factor and absorption. The shields are a count and for each the base and the share it takes. The answer is the flag byte and one double for each Bukkit damage modifier in its order.

| Id | Event | Payload | Result after the flags byte |
|---|---|---|---|
| 16 | BlockBreak | player, x, y, z, state, exp, starts cancelled | drop items int, exp int |
| 17 | BlockPlace | player, placed xyz, new state, old state, against xyz, hand, item, then xyz, new state and old state of the other half of a door, bed or tall plant | none |
| 18 | PlayerInteract | player, action, hand, xyz, face, item. The action is 0 left click in the air, 1 left click on a block, 2 right click in the air and 3 right click on a block, once per click and hand. Then flags where bit 1 is a block and bit 2 an item that can't be used anyway, and bit 4 adds the exact point as three doubles | bit 2 denies the block, bit 4 denies the item, bit 8 allows the item by name |
| 19 | DropItem | player, item, id and xyz of the item entity | bit 2 when changed, then the item |
| 20 | EntityDamage | victim, hit source, hit damage | the parts of the damage |
| 21 | PlayerDeath | player, hit source, death body, message JSON or an empty text, keep inventory flag, show messages flag | bit 2 keep inventory, bit 4 keep level, bit 8 show messages, bit 16 drop experience, then a death body, message JSON, death screen JSON, new points, new level, new total points, the number of slots that stay full and each slot, the number of other kept items and each item |
| 22 | InventoryClick | player, plugin flag, code, slot, button, mode, action name, 1 for a crafting result, 2 for a smithing result, 3 for a map or 0, recipe key or empty, slots, clicked item, cursor | none |
| 23 | InventoryClose | player, plugin flag, code, slots, reason 0 plugin, 1 player, 2 another menu opens, 3 out of reach or gone, 4 death, 5 disconnect, 6 teleport, 7 unloaded or the reason a plugin gave | none |
| 24 | InventoryOpen | player, code, title JSON, slots, the mode and place behind the menu as in host call 148 | none |
| 25 | SignChange | player, xyz, front flag, four lines as JSON | four lines as JSON |
| 26 | ToggleSneak | player, new state | none |
| 27 | ToggleSprint | player, new state | none |
| 28 | Respawn | player, world, x, y, z, yaw, pitch, bed flag, anchor flag, reason | bit 2 when moved, then world, x, y, z, yaw, pitch |
| 29 | ItemHeld | player, from, to | none |
| 30 | SwapHands | player, main item, off hand item | none |
| 31 | FoodLevel | player, level | new level |
| 34 | Consume | player, item, hand | bit 2 with another item to consume, bit 4 with a replacement, then those items in that order |
| 36 | BlockDamage | player, xyz, face, item, instant break flag | instant break int |
| 40 | WorldSave | world index | none |
| 42 | ChunkUnload | chunk x, chunk z, new flag, world | cancel to leave the blocks unsaved |
| 44 | BlockFromTo | from xyz, to xyz | none |
| 45 | BlockBurn | from xyz, to xyz | none |
| 46 | LeavesDecay | xyz | none |
| 32 | PickupItem | player, item, id and xyz of the item entity, items that stay behind | bit 2 when changed, then the item, and bit 4 when it flies to the player |
| 33 | Explode | world, source id, source type, xyz, power, fire flag, the odds of a drop, block positions, state of the block that blew up or minus one, result 1 destroy, 2 destroy with decay or 3 trigger block | yield, then the block positions to break |
| 35 | BedEnter | player, bed xyz, problem, respawn point result, message | bit 2 to sleep in spite of a problem |
| 37 | InteractEntity | player, entity, hand, hit xyz | none |
| 38 | EntitySpawn | type, reason name, world, xyz, entity id, then the spawner xyz for spawner spawns | bit 2 when the spawner event was cancelled |
| 39 | EntityDeath | victim facts, hit source, death body | a death body |
| 41 | ChunkLoad | chunk x, chunk z, new flag, world | none |
| 47 | Piston | piston xyz, direction, extending flag, moved blocks | none |
| 48 | ChangedWorld | player, from world | none |
| 50 | MobDamage | facts of a mob, item or thing, hit source, hit damage | the parts of the damage |
| 52 | PrepareCraft | player, menu code, result, grid items, recipe key or empty, 1 for a repair | bit 2 with a new result item |
| 53 | FurnaceSmelt | world, xyz, source item, result item, recipe key | result item |
| 54 | FurnaceBurn | world, xyz, fuel item, burn time | burn time, 1 to burn, 1 to use up the fuel |
| 55 | MoveItem | world, source container, target container, by source flag, item | item |
| 56 | Crafter | world, xyz, result item, recipe key | result item |
| 57 | Teleport | player, cause, from world and location, to world and location, relative flags as bits of the position packet | bit 2 with a new target, then world, x, y, z, yaw, pitch |
| 58 | DataReload | 1 before the packs load again, 0 after it | none |
| 59 | RecipeChoice | choice id, item | bit 2 when the item matches |
| 60 | ChunkPopulate | world, chunk x, chunk z | none |
| 61 | BlockCommand | world, xyz, sender name, line, minecart id or minus one | bit 2 a Java command took the line, bit 4 it succeeded, then the line, the message count and each sender message as JSON |
| 62 | ResourcePackStatus | player, pack uuid as two longs, vanilla action | none |
| 63 | CustomClick | player, id, then 1 with the payload as SNBT and network NBT, or 0 | none |
| 64 | PreSpawnerSpawn | type, world, xyz, spawner xyz | bit 2 with cancel skips the other attempts |
| 65 | ArmorStandManipulate | player, stand, player item, stand item, slot, hand | none |

Player events 66 to 89. Ids 66 to 69, 75 and 76 lead with the world index.

| Id | Event | Payload | Result |
|---|---|---|---|
| 66, 67 | BucketEmpty, BucketFill | player, block xyz, clicked xyz, face or minus one, hand, held item, result item | item |
| 68 | BucketEntity | player, mob, original item, filled item, hand | item |
| 69 | Fish | player, hook, state, hand or minus one, caught id or minus one, item, exp, hook position | exp, item |
| 70 | ExpChange | player, orb, amount | amount |
| 71 | LevelChange | player, old, new | none |
| 72 | ExpCooldownChange | player, cooldown, reason | cooldown |
| 73 | ToggleFlight | player, flying | none |
| 74 | Animation | player, off hand flag | none |
| 75 | ItemDamage | player, item, damage, original damage | damage, then 1 and the item when a plugin edited it or 0 |
| 76 | ItemBreak | player, item | none |
| 77 | ItemMend | player, item, slot, orb, orb xyz, repair, consumed | repair |
| 78 | AdvancementDone | player, key, message JSON | bit 2 with a new message JSON |
| 79 | StatisticIncrement | player, type, key, old, new | none |
| 80 | EditBook | player, slot, signing, old pages, new pages, title, author | bit 2, then signing, title, author and the pages |
| 81 | Velocity | player, velocity | bit 2 with a new velocity |
| 82 | RecipeDiscover | player, key, notify flag | bit 2 flips the notify flag |
| 83 | ChangedMainHand | player, hand | none |
| 84 | LocaleChange | player, locale | none |
| 85 | EnchantItem | player, xyz, slots, cost, hint key, hint level, button, enchantments as key and level | cost, enchantments |
| 86 | PrepareItemEnchant | player, xyz, slots, bonus, preset cancel flag, three offers as key, level and cost | three offers |
| 87 | PrepareResult | player, menu code, slots with the result last, rename text | bit 2 with a new item, bit 4 to send the whole menu again, then the cost of an anvil a plugin worked out |
| 88 | Trade | player, merchant, result, cost a, cost b, uses, max uses, 1 for an orb, exp, price multiplier bits, demand, special price, 1 | reward flag, price increase, result, max uses, exp, orb flag |
| 89 | PickupExperience | player, orb, orb xyz, value | none |

Block, entity and world events 100 to 139 lead with the world index, except 137 and 139. Events from 155 on lead with it too, and where they name an entity it can be the id alone. A block is x, y, z, and an entity is its id, type and position.

| Id | Event | Payload | Result |
|---|---|---|---|
| 100 | BlockSpread | block, state, source block | state |
| 101, 102, 103 | BlockForm, BlockGrow, BlockFade | block, state, then for BlockForm the entity that forms it, when there is one | state |
| 104 | BlockIgnite | block, cause 0 lava, 1 flint, 2 spread, 3 lightning, 4 fireball, 5 crystal, 6 explosion or 7 arrow, then 0 or 1 with a source block, then an entity or id minus one | none |
| 105 | BlockPhysics | block, state, source block | none. Queued into 139 when no listener needs the result |
| 106 | BlockDispense | block, item, velocity, the entity that puts the item on or minus one | item, velocity |
| 107 | BlockFertilize | block, player or minus one, changed blocks as block and state | changed blocks |
| 108 | BlockCanBuild | block, player, state, buildable flag, hand | buildable flag |
| 109, 111 | FluidLevelChange, MoistureChange | block, state | state |
| 110 | SpongeAbsorb | block, absorbed blocks as block and state | absorbed blocks |
| 112 | NotePlay | block, instrument, note | instrument, note |
| 113 | EntityTarget | entity, target entity, reason | target id or minus one |
| 114 | EntityChangeBlock | entity, block, state, then optional flags for pre-cancelled and for a door a mob breaks, which fires EntityBreakDoorEvent | none |
| 115 | EntityRegainHealth | entity, amount, reason, fast flag | amount |
| 116 | EntityShootBow | shooter, bow, ammo, projectile, hand, force, consume flag | consume flag, 1 when the projectile itself flies |
| 117 | ProjectileLaunch | projectile, shooter id | none |
| 118 | ProjectileHit | projectile, victim id, a flag with block and face, then the shooter id | none |
| 119 | EntityTeleport | entity, from location, to location, then optional from and to world indexes | bit 2 with a new target location and, after world indexes, the target world |
| 120 | EntityCombust | entity, seconds, then 0, 1 with a block or 2 with an entity | seconds |
| 121 | EntityPotionEffect | entity, action, cause, source id, old effect, new effect, override flag | override flag |
| 122 | PotionSplash | sub 0 splash with potion, item, hit id, block and face, and the affected entities with intensity; sub 1 the same with the cloud; sub 2 a cloud applying to entities | the affected entities, for sub 1 a flag that keeps a cloud without effects, or cancel |
| 123 | BreedTame | sub 0 breed with child, mother and father entities, breeder or minus one, item, exp; sub 1 tame with the animal and the owner | exp for 0 |
| 124, 125 | ItemSpawn, ItemDespawn | item entity, stack | stack for 124 |
| 126 | ItemMerge | entity, stack, target entity, stack | none |
| 127 | ExplosionPrime | entity, radius, fire flag | radius, fire flag |
| 128 | EntityPickupItem | sub 0 a pickup and sub 1 a drop with mob, item entity, stack and remaining for sub 0; sub 2 a piglin barter with the piglin, the gold and the goods | the stack for 1, the goods for 2 |
| 129 | EntityAirChange | entity, amount | amount |
| 130 | VillagerTrade | sub 0 acquire or 1 replenish, villager, offer as result, cost count, costs, uses, max uses, 1, exp, price multiplier, demand, special price | offer |
| 131 | Transform | sub 0 with entity, reason, count and new entity, or id minus one; sub 1 slime split with the slime and count | count for 1 |
| 132 | Vehicle | sub 0 create, 1 destroy with attacker and damage type, 2 enter with rider and 3 exit with rider and cancellable flag for every entity that is ridden, 4 damage with attacker, damage type and damage, 5 collision with the other entity | damage for 4, bits 2 and 4 for 5 |
| 133 | VehicleMove | vehicle, from location, to location | queued only |
| 134 | Hanging | sub 0 place or 1 break, the hanging entity, then for 0 the player, block, face (6 for a lead knot, which has none), hand and item, and for 1 the cause, remover and damage type | none |
| 135 | Weather | sub 0 weather or 1 thunder with flag and cause, 2 lightning with the bolt and cause | none |
| 136 | WorldChange | sub 0 structure grow with block, tree type, bone meal flag, player and blocks; 1 portal create with reason, entity and blocks; 2 spawn change with the old spawn; 3 time skip with the clock index, reason and ticks | blocks, or ticks |
| 137 | ServerListPing | address, port, host, host port, client protocol, motd JSON, online, max, version, protocol, favicon, contact, sampled players | bit 2 hides players, then the fields from motd on |
| 138 | Raid | sub 0 trigger with player, 1 wave with leader and ids, 2 finish with winners, 3 stop with reason, after the raid record | none |
| 139 | Batch | a count, then records as kind and bytes, each record starting with its world index | none |
| 140 | ClientOptions | player, locale, view distance, chat visibility, colors, skin parts, main hand 0 left, filtering, listing, particles. No world index | none |
| 141 | TradeResult | player, window, active offer or minus one, result | none |
| 142 | AdvancementRevoke | player, advancement key, criterion, flag when the revoke undoes the advancement | bit 1 keeps the criterion |
| 143 | AdvancementGrant | player, advancement key, criterion | bit 1 refuses the criterion |
| 144 | LootGenerate | table, fill number, opener id or minus one, holder 0 with x, y, z or 1 with an entity, origin, luck, a count and the stacks | a count and the stacks to place, bit 1 cancels the fill |
| 145 | BedLeave | player, bed xyz | none |
| 146 | BedFail | the fields of BedEnter, then whether the bed explodes | message, bit 2 when the bed explodes |
| 147 | Pose | player, 0 glide, 1 swim or 2 pose, then on or off or the pose id. Another entity sends its id, 3 with the pose id or 4 with swimming on or off, then its world, type and position | none |
| 148 | UseUnknownEntity | player, entity id, hand, 1 and the hit position or 0 for an attack. No world index | none |
| 149 | ClientLoaded | player, whether the wait for the client ran out. No world index | none |
| 150 | ItemFrame | frame, player, 0 place, 1 remove or 2 rotate, item | bit 2 when changed, then the item |
| 151 | ChunkEntities | chunk x, chunk z, 1 loaded or 0 about to unload, count and entity ids | none |
| 152 | InventoryDrag | player, plugin flag, code, slots, 1 when each slot gets one item, carried item before and after, count of slots, each with its new item. No world index | bit 2 when changed, then the carried item |
| 153 | Configure | configuring connection. No world index | none, the client waits until it returns |
| 154 | ConfigureAnswer | connection, then 0 with pack id and state, 1 with cookie key and data, 2 when the phase ended, 3 on the Server thread with a custom click id and its payload, or 4 on the Server thread and the configuring connection, channel and bytes of a plugin message. No world index | none, sent without a flag |
| 155 | PlayerJump | player, from location, to location | the position to put the player back to when cancelled, with yaw and pitch |
| 156 | Equipment | entity, count, then the slot, the old and the new stack of each changed slot | none |
| 157 | Resurrect | entity, 0 or 1 for the hand with a totem or minus one, which starts out cancelled | none |
| 158 | Shear | player, entity, tool, hand, count and the drops | a count and the stacks to drop |
| 159 | SetSpawn | player, cause, 1 with a point, world, location, forced flag, 1 to tell the player | 1 with a point, world, x, y, z, yaw, pitch, forced flag, message as JSON or empty |
| 160 | StopUsing | player, item, ticks it was in use | none |
| 161 | AddToWorld | entity | none |
| 162 | RemoveFromWorld | entity | none |
| 163 | Knockback | entity, id of who pushes or minus one, cause, strength, velocity to add, id of what touched it or minus one | the velocity to add |
| 164 | Leash | entity, holder entity, player, hand | none |
| 165 | Unleash | entity, reason, player or minus one, 1 when the lead drops, hand | 1 when the lead drops |
| 166 | Dye | entity, player, color | color |
| 167 | Input | player, bits of the held movement keys | none |
| 168 | PostRespawn | player, world, x, y, z, yaw, pitch, bed flag, anchor flag, reason | none |
| 169 | BlockDrops | player, x, y, z, state, count, then each item entity and its stack | a count, then the id and the stack of each item to spawn |
| 170 | Riptide | player, item, velocity | none |
| 171 | PreAttack | player, entity, 1 when the hit counts | none |
| 172 | Pick | player, 0 with a block or 1 with an entity, item, data flag, hotbar slot, slot of the item or minus one | hotbar slot, slot of the item or minus one |
| 173 | Cooldown | player, item, cooldown group, ticks | ticks |
| 174 | BellRing | block, face, ringing entity or minus one | none |
| 175 | BellResonate | block, count and ids of the raiders | a count and the ids that glow |
| 176 | TntPrime | block, cause, entity or minus one, 1 with the dispenser position or 0 | none |
| 177 | BlockDestroy | block, new state, state of the particles, experience, drop flag | state of the particles, experience, drop flag, 1 to play the effect |
| 178 | BlockBreakBlock | block, position of the block that breaks it, experience, count and the drops | experience, a count and the stacks to drop |
| 179 | Cauldron | block, new state, entity or minus one, reason | new state |
| 180 | Compost | block, item, levels it adds, entity or minus one | levels |
| 181 | FlowerPot | player, block, item, 1 when it goes in | none |
| 182 | LecternInsert | player, block, book | book |
| 183 | Harvest | player, block, hand, count and the stacks | a count and the stacks to drop |
| 184 | ShearBlock | player, block, tool, hand, count and the drops | a count and the stacks to drop |
| 185 | DispenserShear | block, entity, tool, count and the drops | a count and the stacks to drop |
| 186 | PreDispense | block, item, slot | none |
| 187 | FailedDispense | block | 1 to play the click |
| 188 | DispenseLoot | block, player or minus one, table, count and the stacks | a count and the stacks to give |
| 189 | SculkBloom | block, charge | charge |
| 190 | HopperPickup | container, item entity | none |
| 191 | HopperSearch | hopper block, searched block, 1 for the source, 1 with the container it found or 0 | 0 to keep it, 1 for none or 2 with a block |
| 192 | HopperTransfer | source container, target container, 1 when the source moves the item | a count and the source slots it may not use |
| 193 | TargetHit | projectile, block, face, signal | signal |
| 194 | CookStart | block, item, recipe key, ticks | ticks |
| 195 | DamageAbort | player, block, held item | none |
| 196 | BreakProgress | entity, block, progress from 0 to 1 | none |
| 197 | CampfireCook | block, source item, result item, recipe key | result item |
| 198 | SmeltStart | block, item, recipe key, ticks | ticks |
| 199 | BrewStart | block, ingredient, ticks | ticks left, ticks in total |
| 200 | Brew | block, fuel, count and result items | count and result items |
| 201 | BrewFuel | block, fuel item, uses | uses, 1 to use up the item |
| 202 | FurnaceExp | block, experience, player or -1, then the taken item with a player | experience |
| 203 | BeaconState | block, 1 when it turned on | none |
| 204 | BeaconEffect | block, player, 1 for the primary effect, effect key, ticks, amplifier, ambient, particles, icon | the effect again from its key on |
| 205 | EggForm | block, new state, 1 when a dragon died before | new state |
| 206 | Heard | block, game event key, source entity or -1, 1 when the block can hear it | none |
| 207 | VaultState | block, player or -1, old state name, new state name | none |
| 208 | VaultItem | block, item | item |
| 209 | LockCheck | player, block, message JSON | 0 for the key, 1 to open or 2 to refuse, 1 with another key, key item, message JSON or empty, sound key or empty, volume, pitch |
| 210 | AnvilWear | open menu, block, next step from 1 to 3 | next step from 0 to 3 |
| 211 | LecternPage | open menu, block, old page, new page | new page |
| 212 | LecternTake | open menu, block | none |
| 213 | SignOpen | player, block, 1 for the front, cause name | none |
| 214 | SignCommand | player, block, 1 for the front, command line | command line |
| 215 | RecipeClick | player, recipe key, 1 to make as many as possible | recipe key, 1 to make as many as possible |
| 216 | RecipeBook | player, book from 0 to 3, 1 when open, 1 when filtering | none |
| 217 | TradeSelect | open menu, trade | none |
| 218 | LoomPattern | open menu, pattern key | pattern key |
| 219 | StonecutterPick | open menu, recipe key | recipe key |
| 220 | ItemCrafted | player, item | none |
| 221 | CreativeSlot | open menu, slot or -999, item | item, 1 to skip the checks |
| 222 | BundleSelect | open menu, slot, bundle, old index, old item, new index, new item, stacks in the bundle | none |
| 223 | SlotChange | player, menu slot, old item, new item | 1 to count for advancements |
| 224 | BeaconChoice | player, block, primary effect key or empty, secondary effect key or empty | both effect keys, 1 to use up the item |
| 225 | EntityPlace | entity, player, block, face, hand | none |
| 226 | EntityJump | entity | none |
| 227 | Pathfind | entity, position, target entity or -1 | none |
| 228 | CubeMove | entity, 0 to wander or 1 to swim or 2 to turn or 3 for a target, yaw, target entity or -1 | yaw |
| 229 | Turtle | entity, 0 to go home or 1 to dig or 2 to lay, block, eggs | eggs |
| 230 | WitchPotion | entity, 0 to drink or 1 to ready or 2 to throw, target entity or -1, potion | potion |
| 231 | DragonPhase | entity, old phase, new phase | new phase |
| 232 | DragonBreath | entity, fireball or cloud entity | none |
| 233 | DragonFireball | fireball entity, cloud entity, number of targets, target entities | none |
| 234 | CreeperPower | entity, lightning with its type and position | none |
| 235 | CreeperIgnite | entity | 1 to burn |
| 236 | EndermanEscape | entity, reason name | none |
| 237 | EndermanAttack | entity, player, 1 when the player stares | none |
| 238 | EnterBlock | entity, block | none |
| 239 | LoveMode | entity, player or -1, ticks | ticks |
| 240 | SpellCast | entity, spell number | none |
| 241 | ExpBottle | entity, hit entity or -1, 1 for a hit block with block and face, experience | experience, 1 to show the splash |
| 242 | FireworkExplode | entity | none |
| 243 | Zap | entity, lightning with its type and position, new entity | none |
| 244 | PiglinAnger | entity, target entity or -1, ticks | ticks |
| 245 | WoolRegrow | entity | none |
| 246 | Career | entity, profession, 1 when it takes the job | profession |
| 247 | EggHatch | entity, player or -1, 1 when it hatches, number, entity type | 1 when it hatches, number, entity type |
| 248 | OrbMerge | orb entity, taken orb entity | none |
| 249 | HorseTrap | entity, number of players, players | none |
| 250 | EntityIgnite | entity, fuse in ticks | fuse in ticks |
| 251 | PreSpawn | entity type, block, reason name, player a phantom comes for or -1 | bit 2 to stop the whole group |
| 252 | NaturalSpawns | player, radius in chunks | radius in chunks |
| 253 | PlayerChunk | player, chunk x and z, 1 loaded or 0 unloaded | none |
| 254 | PlayerTrack | player, entity | none |
| 255 | PlayerUntrack | player, entity | none |
| 256 | Exhaustion | player, reason name, amount | amount |
| 257 | ReadyArrow | player, weapon, arrow | none |
| 258 | LoadCrossbow | entity, crossbow, hand | 1 to use the ammo |
| 259 | PlayerLaunch | player, item, projectile | 1 to use the item |
| 260 | ElytraBoost | player, rocket item, hand, rocket | 1 to use the item |
| 261 | PickupArrow | player, item entity, arrow | none, the stack of the item entity is taken |
| 262 | Spectate | player, old target or the player, new target or -1 | none |
| 263 | CooldownReset | player, attacked entity, strength | none |
| 264 | ShieldDisable | player, attacker, ticks | ticks |
| 265 | EquipmentSwap | player, held item, slot name, worn item | none |
| 266 | DeepSleep | player | none |
| 267 | Physical | entity, xyz of the block it touches | none |
| 268 | BlockRedstone | xyz, old power, new power | power to use |
| 269 | InsideBlock | entity, xyz | none |
| 270 | PortalEnter | entity, kind 0 nether, 1 end or 2 gateway, xyz | none |
| 271 | PortalReady | entity, kind, target world | target world |
| 272 | PortalTravel | entity, kind, target world, position and rotation, search radius, 1 when a portal may be built, build radius | the same values from the target world on |
| 273 | GatewayTravel | entity, xyz of the gateway, target world, position and rotation | target world, position and rotation |
| 274 | PortalExit | entity, target world, position and rotation, speed before, speed after | target world, position and rotation, speed |
| 275 | NameEntity | player, entity, name json | 1 when the plugin named another entity, name json, 1 when the mob stays |
| 276 | HorseJump | horse, power as a double | |
| 277 | AgeLock | player, baby, item, 1 when the age locks | |
| 278 | BatSleep | bat, 1 when it wakes | |
| 279 | Puff | puffer fish, new state | |
| 280 | ShulkerDuplicate | parent, new shulker | |
| 281 | ElderCurse | elder guardian, player | |
| 282 | StriderCold | strider, 1 when it shivers | |
| 283 | PetDeath | pet, message json | message json |
| 284 | WaterSplash | potion, item, entity it hit, 1 with the block and face it hit, then counted entities it hurts, wets and puts out | the three lists as counted entity ids |
| 285 | BodyArrows | entity, old number, new number, 1 when a reset takes them | new number |
| 286 | Land | entity, xyz of the block, fall distance as a double | fall distance as a double |
| 287 | EffectTick | entity, effect key, amplifier | |
| 288 | ItemDamage | entity, item, wear | wear |
| 289 | Sit | entity, 1 when it sits down | |
| 290 | Smash | attacker, target, weapon, 1 when it smashes | 1 when it smashes |
| 291 | Spin | attacker, target | |
| 292 | Lunge | entity, power | power |
| 293 | Collide | entity, other entity | |
| 294 | Geyser | entity, xyz of the sulfur block, top of the water, added speed | none |
| 295 | EntityMove | entity, old position and rotation, new position and rotation | 1 when the new place changed, position and rotation |
| 296 | EntityBreak | entity, cause name, entity that broke it, damage type, flag for already kept | |
| 297 | BobberState | bobber, name of the new state | none |
| 298 | WardenAnger | warden, target, old anger, new anger | new anger |
| 299 | CubeSwallow | cube, player, swallowed item, offered item | 1 when the item changed, item |
| 300 | GolemTarget | golem, xyz | |
| 301 | GolemSort | golem, item, xyz | 0 for the usual choice, 1 for yes or 2 for no |
| 302 | FertilizeEgg | mother, father, player or -1, food, experience | experience |
| 303 | Construct | new mob, counted xyz of the blocks | |
| 304 | VehicleBlock | vehicle, xyz, speed before the hit | none |
| 305 | VehicleUpdate | vehicle | none |
| 306 | GameEvent | event key, position, entity, radius | radius |
| 307 | MapFilled | player, empty map, filled map | filled map |
| 308 | MapInit | map id | none |
| 309 | FailMove | player, reason, 1 when it passes, 1 when it is logged, old position and rotation, new position and rotation | 1 when it passes, 1 when it is logged |
| 310 | Handshake | host of the handshake, socket address, 1 when the proxy settings read it | 1 and a reason to refuse, or 0 and an optional host, address, player id and properties as JSON |
| 311 | PreLogin | login connection | profile to join with, result name or empty, reason |
| 312 | SyncPreLogin | name, player id, client address, result name or empty, reason | result name or empty, reason |
| 313 | CheckLogin | 0 and a login connection or 1 and a configuring connection, ban reason, 1 when the whitelist is on, 1 for an operator, 1 when the whitelist lets the player in, address ban reason, 1 when the server is full | reason and login event result, with flag bit 1 for a refusal |
| 314 | BeginConfigure | configuring connection | none |
| 315 | Links | configuring connection, links record | links record |
| 316 | Conduct | configuring connection, optional text | optional text |
| 317 | EntryPlace | configuring connection, position, yaw, pitch, 1 for a new player | world, position, yaw, pitch |
| 318 | JoinPlace | player, position, yaw, pitch | world, position, yaw, pitch |
| 319 | ConnectionClose | name, player id, client address | none |
| 320 | Kick | player, reason, cause | reason |
| 321 | Query | 1 for the full answer, client address, text, version, map, players, player limit, host, port, names | 1 when it changed, text, version, map, players, player limit, host, port, plugins, names |
| 322 | WhitelistToggle | 1 when it turns on | none |
| 323 | WhitelistState | name, player id, 1 when added | |
| 324 | UnknownCommand | sender, line, message, context | message or empty, with flag bit 2 when it changed |
| 325 | ClientTickEnd | player | none |
| 326 | UncheckedSign | player, xyz, 1 for the front, four lines | |
| 327 | Suggestions | player, typed line, start, length, entries with an optional tooltip | start, length and entries, with flag bit 2 when they changed |
| 328 | Decorate | sender, message | message, with flag bit 2 when it changed |
| 329 | Locate | xyz, radius, 1 to skip known structures, structures | with flag bit 2 xyz and a structure, with flag bit 4 xyz, radius, 1 to skip known structures, structures |
| 330 | Difficulty | sender, difficulty | none |
| 331 | GameRule | sender, rule, value | value |
| 332 | BorderBounds | 1 when it moves, old size, new size, ticks | new size, ticks |
| 333 | BorderFinish | old size, new size, ticks | none |
| 334 | BorderCenter | old x and z, new x and z | x, z |
| 335 | StructureStart | structure, chunk x and z, box | |
| 336 | StructurePlace | structure, chunk x and z, box, 1 for a command | token, 0 when nothing waits for the blocks |
| 337 | StructureTransform | token, chunk x and z, lowest y, states of the chunk before, placed blocks, block entities and entities | states, 0 to drop 1 to keep and 2 to change each entity, block entities, changed and new entities |
| 338 | BeforeLookup | name | 0, or 1 and a player id |
| 339 | LookedUp | player id, name | none |
| 340 | BeforeFill | player id, name | name, properties |
| 341 | Filled | player id, name, properties | properties |
| 342 | GameMode | player, game mode, cause | message for the source of the command |
| 343 | BlockEntityLost | world key, block entity type, x, y, z, plugin data | none |
| 344 | LootReplenish | player, 0 with a block position or 1 with an entity, refused flag | |
| 345 | Reconfigure | connection | none |
| 346 | EntityRemove | entity, cause | none |
| 347 | OwnEntity | entity id, what: 1 hurt with the hit and the amount, 2 die with the hit, 4 kill, 8 remove with a died flag, 16 interact and 32 use with the player id, hand and place, 64 touch with the player id, 128 push with the id of the other entity and the push, 256 ride and 512 carry with the id of the other entity and a force flag, 1024 voice with 0 ambient, 1 hurt or 2 death and the hit of the last two, 2048 strike with the id of the other entity, 4096 shoot with the id of the other entity and the power | nothing for the usual, else the result byte with 2 for done and 4 for yes, then the push that is left or the sound, volume and pitch |
| 350 | Packet | player or minus one before the game, connection as a long, state from 0 for handshake to 4 for play, 1 for clientbound or 0, packet id, address bytes, body | nothing to let it pass, 1 to drop it, or 2 with the id and body of the replacement |
| 511 | Permission question | player, permission | 1 when the player has it, 2 when not, 0 when Java does not know the player. No listener hears it |
| 512 | Account question, on a network thread | name, digest, address or an empty text | empty when no plugin replaced the session service, so that Rust asks Mojang. Else 1 with the name, the id and the properties of the account, 2 when the client does not own it, 3 when the service did not answer. No listener hears it |

- A login connection is an id, name, player id, properties, client address, socket address, proxy address, virtual host, transferred flag, the name and player id the client claimed and the id of its plugin pipeline as a long, or 0 when no plugin hooked it. A configuring connection adds the brand, the client options and the plugin channels the client listens to.
- An address is 0 when it is missing, or 1 with the IP as text and the port. An optional text is 0 or 1 and the text. An empty reason means that there is none.
- The events 137, 153, 154, 310, 311, 317, 321, 338 to 341, 345 and 350 run on network workers, apart from the parts of 154 named above. The events 335 to 337 and 343 run on world generation workers. The answers of 311, 312, 315 to 318, 321, 336, 337, 338, 340 and 341 have no flag byte. A sender is a player, -1 for the console or -3 for nobody.
- A container is 1 with a block position or 0 with the id of an entity such as a hopper minecart.
- A location is x, y, z, yaw and pitch, and an effect is a flag, key, duration, amplifier, ambient, particles and icon.

- Items are length prefixed item codec bytes. Doubles travel as their 64 bit patterns.
- Events 44 to 47 start their payload with the world index. Event kinds end at 347, and 350 carries packets.
- Teleport causes are 0 command, 1 ender pearl, 2 consumable effect, 3 spectate, 4 nether portal, 5 end portal, 6 dismount and 7 exit bed. A location is x, y, z, yaw and pitch.
- Spawn reasons travel as the name of the Bukkit SpawnReason, such as NATURAL or SPAWNER_EGG.
- Action in PlayerInteract is 0 for left air, 1 for left block, 2 for right air and 3 for right block.

## Plugin menus

A menu record is an int code, the title as JSON text, an int slot count, then one length prefixed item per slot.

| Code | Menu |
|---|---|
| 1 to 6 | Chest with that many rows |
| 100 | 3x3 dispenser |
| 101 | Hopper |
| 102 | Shulker box |
| 110 to 112 | Furnace, blast furnace and smoker |
| 113 to 125 | Crafting, anvil, enchanting, brewing, beacon, grindstone, loom, cartography, smithing, stonecutter, lectern, crafter and jukebox |
| 126 | Merchant |
| 200 | Mount inventory |
| 0 | Player inventory |

- Rust publishes the open menu of each player at the end of an open and of every player tick, and host op 148 reads it. Java binds a built view to that window by its token, and a menu opened in the world to the view of its open event.
- Typed ints by kind are anvil text flag, repair count, cost, maximum cost and bypass flag; beacon levels and effects; enchanting seed then clue, level and cost of each offer; lectern page; loom and stonecutter selection; crafter disabled mask and power; merchant trade, level and experience.
- Typed texts are the anvil rename text, the enchanting offer keys, the loom pattern keys and the stonecutter recipe ids.

## Commands

- up_commands writes the plugin labels and aliases a player may see, joined by newlines. Java hides commands whose silent permission test fails, then AsyncPlayerSendCommandsEvent and PlayerCommandSendEvent may change more.
- An answer of mark 4 alone means a worker still runs AsyncPlayerSendCommandsEvent. The list then comes as the labels of host op 50 for that player.
- With plugins Java also decides the vanilla commands, like Paper. An entry led by mark 1 is a vanilla label the player sees, one led by mark 2 a label the player may run, and an entry of mark 3 alone says Java decided them. Marks are the control characters with codes 1, 2 and 3.
- Player minus one gets the labels the console may use, with no marks and no event.
- Rust merges the plugin labels as greedy ask server nodes into the client tree on join, after operator changes and when player_set_state gets field 16. Brigadier plugin nodes come through host op 50.
- up_tab_complete gets the line without the slash. A request led by mark 1 asks only the plugin command, without AsyncTabCompleteEvent. The answer is completions joined by newlines. A first line of mark 2 and a number gives where they start in UTF-16 units, otherwise they replace the last word. An entry may carry a tooltip as JSON after mark 1. An answer of mark 3 alone means no plugin handled it.
- Console lines go to up_console_command first, with one leading slash removed, so //wand reaches plugins as /wand. It returns 1 when Java handled or cancelled the line, and 0 sends it to the vanilla dispatcher.
- Rust runs commands of Rust plugins itself. A line of a player or the console that starts one is led by mark 1 with the control character of code 1. Java then only fires the command event and answers 0 with the line unchanged. A line a listener changed runs through host op 42.
- Sender minus two is the RCON remote console.
- player_op_level reads ops.json through Rust. player_set_op_level edits it at once and resends the command tree in the next main window.

## Login

- A login fires PreLogin on a blocking worker, then SyncPreLogin on the Server thread, then runs the ban, whitelist, address ban and full checks of vanilla. CheckLogin runs those checks on the Server thread when a plugin listens, once at the login and once at the end of the configuration.
- A player that is already online is kicked before the new connection goes on.
- up_player_login runs on the Server thread after Rust reserves the entity id and before the player spawns, when the Login flag is set. A player the checks refuse gets this far too then. Zero lets the player in, a negative number means the call failed and keeps a refusal, anything else is one more than the length of the reason. A denial disconnects the player without a quit event.

## Player state

player_state fills sixteen longs. Doubles travel as their bits.

| Field | Value | Writable |
|---|---|---|
| 0 | game mode id | yes, through the game mode change |
| 1 | previous game mode id, minus one when none | no |
| 2 | health | yes |
| 3 | max health | no |
| 4 | food level | yes |
| 5 | saturation | yes |
| 6 | exhaustion | yes |
| 7 | experience level | yes |
| 8 | progress to the next level | yes |
| 9 | total experience | yes |
| 10 | flags | allow flight and flying bits |
| 11 | vanilla walk speed, half the Bukkit value | yes |
| 12 | vanilla fly speed, half the Bukkit value | yes |
| 13 | held hotbar slot | yes |
| 14 | ping in milliseconds | no |
| 15 | client view distance | no |
| 16 | write only, resends the command tree | yes |

| Flag | Meaning |
|---|---|
| 1 | Allow flight |
| 2 | Flying |
| 4 | Sneaking |
| 8 | Sprinting |
| 16 | On ground |
| 32 | In water |
| 64 | Sleeping |
| 128 | Blocking |

- Writes are deferred. Game mode goes through the same path as the gamemode command. Flight and speeds go out as PlayerAbilities, health and food as SetHealth, experience as SetExperience.
- player_address writes the 4 or 16 IP bytes, then the port as two big endian bytes.
- player_client_info kinds are 0 locale, 1 client brand, 2 virtual host as host and port, and 3 to 10 the client options. Kind 11 is the login event result and the reason of a refused player as two lines. Kind 12 lists the plugin channels the client named before the join with zero characters between them.

## UI

| Kind | Data |
|---|---|
| 0 | Action bar JSON |
| 1 | Title JSON |
| 2 | Subtitle JSON |
| 3 | Fade in, stay and fade out ticks as three ints |
| 4 | Clear the title, no data |
| 5 | Tab list header JSON |
| 6 | Tab list footer JSON |
| 7 | Tab list name of this player for everyone, empty data resets it |
| 8 | Boss bar record |
| 9 | Clear the title and reset its times, no data |
| 10 | Resource pack push: UUID as two longs, URL, hash, required flag, prompt JSON or empty |
| 11 | Resource pack pop: 0 for all, or 1 and the UUID as two longs |
| 12 | Server links: count, then per link a known kind or minus one, a label JSON used for minus one, and the URL. Player id minus one sets the links every joining player gets |
| 13 | Custom report details: count up to 32, then key and value strings |
| 14 | Tab list header JSON and footer JSON as two byte strings |

- Rust keeps the header and footer per player and sends both on each change. Kind 14 changes both with one packet.
- A boss bar record is the UUID as two longs, an int op, then the op data.

| Op | Data |
|---|---|
| 0 add | float progress, int color, int overlay, int flags, text name JSON |
| 1 remove | none |
| 2 progress | float progress |
| 3 name | text name JSON |
| 4 style | int color, int overlay |
| 5 flags | int flags, 1 darken, 2 music, 4 fog |

## Plugin messages

- player_plugin_message sends a custom payload at once.
- Rust routes incoming custom payloads to up_plugin_message in the main window. minecraft:register and minecraft:unregister always go, other channels only when the PluginMessage flag is set.

## Scoreboards

player_scoreboard_ops applies a batch of records to one client. Each record is an int op and its fields. Text fields are JSON components.

| Op | Fields |
|---|---|
| 0 objective add | text name, objective fields |
| 1 objective remove | text name |
| 2 objective update | text name, objective fields |
| 3 display slot | int slot, text objective, empty clears |
| 4 score set | text owner, text objective, int value, text own name or empty, number format, int locked |
| 5 score reset | text owner, text objective, empty resets every objective |
| 6 team add | text name, team fields, int count, count texts |
| 7 team remove | text name |
| 8 team update | text name, team fields |
| 9 team join | text name, int count, count texts |
| 10 team leave | text name, int count, count texts |
| 11 criteria | text criteria, text owner, int 1 for a new value or 0 for a difference, int number |

- Objective fields are text display, int render type with 0 integer and 1 hearts, number format, text criteria and int update flag.
- A number format is an int kind with 0 none, 1 blank, 2 fixed and 3 styled, and a text with the component or the style.
- Team fields are text display, text prefix, text suffix, int name tag visibility, int collision rule, int color, int options and int death message visibility.
- Visibility and collision use the vanilla ids 0 always, 1 never, 2 other teams, 3 own team. Color is the vanilla format id or minus one for none. Option bit 1 is friendly fire and bit 2 sees friendly invisibles.
- Display slots are 0 list, 1 sidebar, 2 below name, then 3 to 18 for the team color sidebars.
- The main scoreboard of plugins is the one the server saves and commands change. Java keeps a copy and the Server host op 23 keeps both equal. Mode 0 takes the number of the last answer and returns the next number with every change since, mode 1 applies records, mode 2 sets the criteria that objectives of plugins follow, and mode 3 takes an entity id and shows or hides the scoreboard of the server.

## Inventories

- player_inventory_read writes an int slot count, then each slot as bytes with an int length in front. A slot holds vanilla item network codec bytes, and length zero is an empty slot.
- Containers are 0 the player inventory with 41 slots in vanilla index order and then the body and saddle slots, 1 the ender chest with 27, 2 the open menu, 3 the cursor with one slot and 4 the crafting grid of the inventory with the result first.
- player_inventory_write sets one slot from codec bytes, empty clears it. It is deferred and sends SetPlayerInventory for the player inventory. Bad slots return -2.
- The client creative inventory packet updates the Rust inventory too.

## World

- World 0 is the overworld and other ids are those of the world list. An unknown id returns -1, and world_loaded_chunks answers every world.
- world_block_states takes x, y and z per position and writes a state id each, minus one when the chunk is not loaded.
- Chunk data is not safe to read while tile stages run. Rust answers world_block_states only on the Server thread, outside the tile stages or inside a lent lease. A lent read outside that lease stops the other tiles first. Every other call returns -2 and Java falls back.
- world_set_blocks takes x, y, z and state id per record. Writes are deferred, each sends a BlockUpdate to players that see the chunk, and reads see them at once.
- world_loaded_chunks writes keys with x in the low half and z in the high half. Rust refreshes the list in the commit phase when the chunk count changes and every twenty ticks.

world_info fills sixteen longs.

| Field | Value | Writable |
|---|---|---|
| 0 | full time | yes |
| 1 | ticks of the clock the world follows, 0 without one | yes |
| 2 | weather bits, 1 rain, 2 thunder and 4 daylight | the first two |
| 3 | rain timer, the ticks until rain starts or stops | yes |
| 4 | difficulty id | yes |
| 5 to 7 | spawn x, y and z | yes |
| 8 | seed | no |
| 9 to 11 | border center x, z and size as double bits | no |
| 12 | 1 when the clock is paused | yes |
| 13 | spawn yaw as float bits | no |

- Other worlds answer with their own clock, weather, difficulty, seed and spawn.
- world_set_info returns -2 for any other field.

## Registries and tags

Sub op 28 of the server call does the work of plugin bootstrappers. It needs the main window and starts with a mode.

| Mode | Input | Answer |
| --- | --- | --- |
| 0 | registry | a count, then the key and JSON of each entry in the order of the ids |
| 1 | registry, key, 0 and JSON or 1 and network NBT | an empty text or why the entry cannot join |
| 2 | none | none, loads the data packs when they are not loaded |
| 3 | registry | a count, then each tag with its lines as id and flags, 1 for a tag and 2 for required |
| 4 | a count, then registry, tag and member ids of each tag | none, replaces every tag plugins filled |
| 5 | none | none, forgets the data packs of plugins |
| 6 | pack id, title as JSON, always on flag, load first flag, pack.mcmeta, files by path under data | the compatibility of the pack |
| 7 | pack id | none, takes the pack out |
| 8 | none | none, lays the chosen packs over the data of the game |

- registry_snapshot writes every entry in network id order as a text key, an int fact count and the facts as ints.
- Item facts are max stack size, max damage with zero when unknown, and the block network id or minus one.
- Block facts are the first state id, the state count, the default state id, flag bits and light emission. Flag bit 1 is a solid default state, 2 air, 4 replaceable and 8 a fluid.
- Other registries list keys with no facts. Rust knows the synced data registries and the built in registries it embeds.
- tag_snapshot writes each tag as a text name, an int count and the member network ids.
- next_entity_id reserves an id from the same counter as Rust entities.

## Server

- tick_times writes up to one hundred full tick durations in nanoseconds, newest first.
- request_shutdown starts an orderly stop and kicks players with the JSON message.
- account_lists lists are 0 operators, 1 whitelist, 2 banned players and 3 banned addresses. Each record is seven texts, the UUID or address, name, operator level, source, reason, created and expires.
- account_list_edit takes op 0 add or 1 remove and one record. It returns 0 when the list changed, 1 when not and -1 for a bad record. Rust saves the json file.
- Operator changes through this slot resend the command tree of an online player in the next main window.

## Threads

- Upcalls run on the Server thread, except the channel upcalls, the generator stub and the events that the table of up_event gives to workers.
- Move events fired during a tile pass reach the Server thread through lease lending. The tile worker waits until Java returns.
- Downcalls may come from any Java thread. Writes outside the main window are deferred to the commit phase, reads see pending writes.
- Every upcall body catches Throwable, since an exception escaping an upcall kills the JVM.
- No Rust lock is held across an upcall. Leaf downcalls take only short locks.
