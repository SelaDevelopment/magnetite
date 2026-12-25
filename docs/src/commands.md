# Server commands

Players see the command tree a vanilla dedicated server of the same version sends, plus Magnetite's own commands and the commands of plugins. The vanilla part is dumped from the official jar during `cargo xtask extract`, one tree per permission level, so tab completion and argument hints of vanilla commands match vanilla exactly.

## Permissions

| Level | Who |
|---|---|
| 0 | Every player |
| 1 to 4 | Operators listed in ops.json |
| 4 | The console |

`op <name>` grants the level set by `op-permission-level` in server.properties. The files ops.json, whitelist.json, banned-players.json and banned-ips.json use the vanilla format, so they can be copied between servers.

In online mode, a name that is neither online nor cached is looked up at Mojang like vanilla and kept in usercache.json. The command finishes when the answer arrives while the server keeps ticking. Functions and command blocks cannot wait, so their first run with an unknown name fails and starts the lookup.

## Working commands

| Group | Commands |
|---|---|
| Chat | help, list, me, msg, tell, w, teammsg, tm, say, tellraw, title, random, dialog |
| Players | gamemode, defaultgamemode, teleport, tp, kill, kick, spawnpoint, transfer, spectate, ride, rotate, spreadplayers, swing, fetchprofile |
| Admin | op, deop, ban, ban-ip, banlist, pardon, pardon-ip, whitelist, stop, save-all, save-on, save-off, setidletimeout |
| World | time, weather, difficulty, seed, setworldspawn, setblock, fill, fillbiome, clone, summon, locate, place, forceload, worldborder, gamerule, tick, environmentattribute, version |
| Items | give, clear, item, loot, enchant, recipe |
| Survival | effect, experience, xp, damage, attribute |
| Data | data, execute, function, schedule, return, reload, datapack, scoreboard, team, trigger, tag, bossbar, stopwatch, advancement, compute, debug, perf |
| Effects | particle, playsound, stopsound, posteffect, waypoint |
| Magnetite | tps, memory, ping |
| Without plugins too | plugins, restart |
| With a plugin installed | version, paper, mspt, callback |

- `version` tells how many builds the server is behind, see [Updates](getting-started.md#updates).
- `ver` and `about` are short for `version`, `pl` for `plugins` and `?` for `help`.
- `execute` supports every modifier, condition and store target, with vanilla fork and redirect rules.
- Data pack functions load from `datapacks` in the world folder, with macros and the load and tick tags.
- `execute on` supports every relation: owner, leasher, target, attacker, origin, controller, vehicle and passengers.
- Selectors with a position filter only match entities in the source's dimension, like vanilla.
- `random` keeps vanilla sequences, saved in random_sequences.dat, and loot tables draw from them.
- `loot ... kill` uses the source entity as the killer, so its looting applies.
- `item` takes slot sources: slot ranges such as `container.*`, ids from the `slot_source` folder of a data pack, and inline snbt definitions of the group, filtered, limit_slots, slot_range, contents and empty types. `replace` and `fill` need a source slot, `override` empties the slots left over, and `modify` counts every slot it sets. A source that selects no slot names its slot range or id, or says the specified slots when it was inline.
- `execute if items` and `if slots` count the stacks and slots of every selected entity. Item predicates take component tests such as `count~{min:2}`, `damage=5` and `!custom_data|enchantments~[...]`. The `~` tests look inside potions, containers, bundles, fireworks, trims, books, attribute modifiers, jukebox songs and villager variants, with the contains, count and size parts of collection tests.
- Players have the cursor, the crafting grid and the ender chest as slots, and keep a body and a saddle slot that save with their equipment. Mobs have their inventories, the donkey chest and horse inventories, and item frames, armor stands, arrows, fireballs and item displays have their own slots.
- Loot tables take the slots entry, which drops what a slot source reaches. A dying mob gives the entry its own inventory and the slots of its attacker, of the direct attacker and of the last player that hurt it. A broken block gives it the slots of whoever broke it or used it.
- `loot replace` takes one numbered slot and fills the slots after it in order. A block start outside the container fails with the slot number.
- `item`, `execute if items` and `loot insert` roll the loot of a container nobody opened before they read its slots. `execute if slots` with a plain slot range only counts and leaves it.
- The environment_attribute_check condition works in predicates, loot tables, enchantments and advancements. It reads the time, the weather and the biome at the place it runs.
- `setblock`, `fill` and `clone` apply block entity data.
- `debug start` and `stop` write a profile to the debug folder, `debug function` writes a vanilla trace, and `perf` records up to 10 seconds into a zip.
- With `RUST_LOG=info,magnetite::game=debug` the server logs a line every 30 seconds with the average tick time, the slowest tick and its biggest parts, the time per phase and its parts, and the player, entity and chunk counts. It costs nothing when that level is off.
- `jfr` fails as vanilla does without Flight Recorder, and `test` is not supported.
- `worldborder` applies to the source's dimension, since each dimension has its own border.
- `time` and `weather` change only the source's dimension. `time` follows the clock of that dimension and `time of <clock>` names one. The Nether follows no clock.
- Block position commands use the build height of their own world, including `execute in` and the `from` and `to` worlds of `clone`. An unloaded position is reported before an out of world one, like vanilla.
- `place` follows vanilla's loaded chunk rule, which tests y 0, so it fails as unloaded in a world whose height leaves out y 0.

Plugin commands are tried first and override vanilla ones with the same name.

Console lines run as level 4. Typing stop in the console or in game stops the server cleanly.

On a terminal the console has tab completion and history. Hosting panels that set P_SERVER_UUID, and terminals with TERM set to dumb get plain lines instead.

## Joining

Banned players and addresses, players missing from an enabled whitelist and players over the slot limit are turned away after login with the vanilla messages.

## ping

`/ping` shows your own latency and `/ping <player>` shows another player's. Every player can use it. Turn it off with `ping = false` under `[commands]` in magnetite.toml.

## memory

`/memory` needs level 1, so every operator can use it. It shows the memory the server process holds now and at its peak, close to the number the panel or docker stats show. It then splits that number up: the Java heap, used, held and maximum; Java memory outside the heap, for loaded classes, compiled code and buffers; and the rest, which is Rust and the JVM's own threads and collector. Java numbers appear only when plugins run, and update once a second.

## tps

`/tps` needs level 1, so every operator can use it. In an iron and rust palette with color only on health numbers, it shows ticks per second over 5 seconds, 1 minute and 5 minutes, tick time with percentiles, a load bar, how many Lattice threads ran tile work in the last tick, time per phase, the slowest tiles and world counts.
