# Ferrofluid

Ferrofluid is a separate server built on Magnetite for networks with many worlds, such as minigames, skyblock islands and survival servers. It keeps a world in one small file and can share its worlds between servers. Magnetite itself contains nothing of it, so you only get it by running Ferrofluid.

Everything else on this site also holds for Ferrofluid. It runs the same Java and Rust plugins and reads the same settings.

## Download

Pick Ferrofluid on the [download page](/download/#ferrofluid) and set it up [like Magnetite](getting-started.md#download). The server file is ferrofluid.exe on Windows and ferrofluid on Linux. The source is on [GitHub](https://github.com/SelaDevelopment/ferrofluid).

## Storage

The first start writes two settings files. ferrofluid.toml holds the storage of worlds and [magnetite.toml](getting-started.md#magnetitetoml) everything else. Servers with the same storage share their worlds.

```toml
# Stored worlds that load when the server starts.
load = ["lobby"]

[storage]
type = "folder"
path = "stored-worlds"
```

| Type | Keys |
|---|---|
| folder | path |
| redis | url, prefix |
| mysql, mariadb | host, port, user, password, database, prefix |
| s3 | endpoint, region, bucket, folder, access_key, secret_key, path_style |
| h2 | database, user, password, and host and port for an H2 server that runs already |

- The database or bucket must exist. Ferrofluid makes its own tables and keys.
- Without a host, H2 runs in a small Java process beside the server and needs Java 11 or newer. Only one server can use its file at a time. The H2 user must be an admin of the database.
- S3 services must support conditional writes. Ferrofluid refuses the others when it starts.
- The file holds passwords, so keep it out of public folders and repositories.
- Connections to MySQL, MariaDB and H2 are not encrypted, so reach them over a private network. Redis is encrypted with a rediss address and S3 with an https one.

## Commands

All of them need operator level 4 or the permission ferrofluid.command.ferro.

| Command | What it does |
|---|---|
| /ferro list | Lists the stored worlds |
| /ferro create \<name\> \<type\> | Stores a new world and loads it. The type is normal, flat or void |
| /ferro load \<world\> | Loads a stored world and saves its changes |
| /ferro tp \<world\> | Takes you to the spawn of a loaded world, also to overworld, the_nether and the_end |
| /ferro instance \<template\> \<name\> | Loads a copy that forgets its changes when it unloads |
| /ferro unload \<world\> | Unloads a world and stores what changed |
| /ferro copy \<world\> \<name\> | Stores a copy under a new name |
| /ferro delete \<world\> | Deletes a stored world |
| /ferro import \<name\> \<path\> | Stores a .slime file, a .ferro file or a world folder |
| /ferro export \<world\> \<path\> | Writes a world with region files into an empty folder |

- A void world is empty except for one bedrock block at 0 64 0, where players arrive.
- Send others with /execute as \<player\> run ferro tp \<world\>.
- Only one server at a time can load a world with saving. Any number of servers can load instances of it.
- A running world is stored every few seconds, and only the parts that changed are sent.
- After a crash the next start sends what was not stored yet.

## Worlds from other servers

`/ferro import` reads the .slime files of Advanced Slime Paper and plugins that use its format, versions 10 to 13. For an older file, load and save the world once with a current Advanced Slime Paper.

Chunks from before Minecraft 26.3 are only partly upgraded, and items, mobs and renamed blocks in them can get lost. Upgrade such worlds with the vanilla server first. Chunks from 1.17 or older do not load.

## Worlds without storage

A file in the folder of a world, such as world/dimensions/minecraft/lobby, is enough to use the format on one server.

| File | What it does |
|---|---|
| world.ferro | Saves the world in this file. Start with an empty file for a new world. |
| template.ferro | Resets the world every time it loads |

Worlds without such a file keep their region files as in Magnetite.

## Java plugins

```java
Ferrofluid worlds = Ferrofluid.get();
worlds.instance("arena", "game-1").thenAccept(world -> player.teleport(world.getSpawnLocation()));
```

The class is dev.ferrofluid.api.Ferrofluid in the Magnetite API jar of Ferrofluid. Every method returns a CompletableFuture that completes on the Server thread. `Ferrofluid.find()` is empty on other servers.

## Rust plugins

```rust
use magnetite_api::ferrofluid::Ferrofluid;

if let Some(worlds) = Ferrofluid::find(server) {
    worlds.instance("arena", "game-1", |world| match world {
        Ok(id) => tracing::info!("the arena is world {id:?}"),
        Err(e) => tracing::warn!("no arena, {e}"),
    });
}
```

Use the magnetite-api crate of the Ferrofluid repository. The same plugin still loads on Magnetite, where `find` gives nothing.

## Limits

- A server holds at most 256 worlds at a time.
- Every new world name keeps a little memory until the server restarts, so reuse the names of instances.
