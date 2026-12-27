# Moving from Paper or Folia

Magnetite is an alternative to Paper and Folia that keeps your worlds, your server.properties and your plugin jars. This page shows what changes and how to move a server over.

## Is it for you?

- Magnetite fits when many players share one world, you need your Paper plugins and you are fine with young software.
- Stay on Paper when you run a network today and every plugin has to work.
- World editors work, and they also regenerate regions and grow trees and features. Of the entity classes that plugins write themselves, only some methods run, such as the tick method.

## What changes

| Topic | Paper | Folia | Magnetite |
|---|---|---|---|
| One world ticks | On one main thread | In parallel, by region | In parallel, by tile |
| A crowd in one place | Shares the main thread | Merges into one region on one thread | Is spread over tiles that tick in four parallel passes |
| Plugins | All Paper plugins | Only plugins that declare folia-supported | Both. All Java plugins run on one Server thread, also those that declare folia-supported |
| Teleport in plugins | Sync and async | Async only | Sync and async |

Read [how tiles work](architecture/lattice.md) and [which thread runs a plugin](plugins/threading-rules.md) for the details.

## Move the server

1. Stop the old server and make a copy of its whole folder.
2. Unzip the [build for your platform](/download/) into a new empty folder.
3. Copy these from the old folder into the new one:
   - the world folder, which also holds the Nether, the End and plugin worlds
   - the plugins folder
   - server.properties and server-icon.png
   - ops.json, whitelist.json, banned-players.json and banned-ips.json
   - commands.yml, help.yml and permissions.yml, if you changed them
4. Install Java 25 for the plugins.
5. Run start.bat on Windows or bash start.sh on Linux. The first start stops until you accept the Minecraft EULA in eula.txt.
6. If players join through Velocity or BungeeCord, set the mode and the secret in magnetite.toml. See [Proxies](getting-started.md#proxies).

Paper worlds open without conversion and keep their seed, settings, unique ids and the data plugins stored on them. A world from an older Minecraft version may need an upgrade first. See [Older worlds](architecture/storage.md#older-worlds).

## What stays behind

- The settings in spigot.yml and in Paper's config folder have no effect. Only the restart script and its message in spigot.yml are used.
- disable-saving of players, advancements and stats is now under `[saving]` in magnetite.toml. See [Saving players](getting-started.md#saving-players).
- advancements.disabled of spigot.yml is now disabled under `[advancements]` in magnetite.toml. See [Turning off advancements](getting-started.md#turning-off-advancements).
- bukkit.yml is read for the world generators and biome providers of plugins and for `connection-throttle`. Copy it when you use them.
- Magnetite keeps its own settings in [magnetite.toml](getting-started.md#magnetitetoml).

## Going back

Magnetite saves worlds in the same format. A world can go back to a Paper server of the same Minecraft version.
