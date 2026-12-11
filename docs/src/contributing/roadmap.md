# Roadmap

Ordered by risk: the riskiest assumptions are tested first.

| Milestone | State | Remains |
|---|---|---|
| M0 Repo, extractor, codegen, oracle, docs, API crates | Done | |
| M1 Protocol, login, flat world, Lattice, entity tracking, chat | Done | |
| M2 Plugin host: Server thread and lease lending, minimal Bukkit | Done | |
| M3 Anvil load and save, chunk loading, block edits, light, async IO | Done | |
| M4 Bridge ABI 5: events, menus, item meta, Brigadier commands, paper-plugin.yml, plugin worlds | Done | |
| M5 Survival gameplay: crafting, containers, hunger, XP, effects, fluids, redstone | Done | |
| M6 Mobs: goals, pathfinding, spawning, villagers, projectiles, vehicles | Done | |
| M7 Scale: Velocity, BungeeCord and PROXY protocol, interest management | Mostly done | Flat chunk light, the tab list and advancement checks were cut for join storms. A large soak has not been recorded in the repository. |
| M8 World generation | Done | |
| M9 Compatibility breadth | Done for the supported plugins | World editors need a community adapter for edits. Plugins that need full protocol or server class mirrors and stay out of scope. See [Compatibility](../plugins/compatibility.md). |
| M10 Rust native plugins | Done | Hot reload, and an ABI that is not version locked |
| M11 Remaining parity: Nether, End, portals, advancements, recipe book, scoreboards, boss bars, raids, maps, statistics, villager brains, data pack dimensions | Done | |

The protocol covers all 260 packets, checked against vanilla. The command set is the full vanilla 26.3 set, including execute, functions and data packs. Redstone matches vanilla tick by tick.
