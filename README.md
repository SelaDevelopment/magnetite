<div align="center">

# Magnetite

**A Minecraft Java Edition server written from scratch in Rust that runs Spigot and Paper plugins.**

[![CI](https://github.com/SelaDevelopment/magnetite/actions/workflows/ci.yml/badge.svg)](https://github.com/SelaDevelopment/magnetite/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/SelaDevelopment/magnetite)](https://github.com/SelaDevelopment/magnetite/releases/latest)
[![License](https://img.shields.io/badge/license-GPL--3.0-6E7680)](LICENSE)

</div>

> [!NOTE]
> Magnetite is written by AI coding agents, directed and reviewed by its maintainers.

## Features

- World generation, light and redstone are compared with a vanilla server in oracle tests, block by block and tick by tick.
- Worlds are split into 4 by 4 chunk tiles that tick in four parallel colour passes, so tiles that tick together never share a chunk.
- Spigot and Paper plugins run unmodified on a Server thread, and plugins that declare folia-supported run in parallel.
- Plugins can be written against a native Rust API or a Java API built on paper-api.
- Packets are encoded once per broadcast and batched per tile.

## Status

Magnetite is in active development, so make sure to back up your worlds and server files before running it, just in case.

| | |
|---|---|
| Minecraft | Java Edition 26.3, protocol 777, data version 5023 |
| Gameplay | Survival, the Nether and the End, mobs, villagers, raids, redstone, the full command set and data packs |
| Plugins | Permission, economy, chat, world management and packet level plugins work. World editors need a community adapter for edits |
| Proxies | Velocity, BungeeCord and the PROXY protocol |

The [compatibility page](https://seladevelopment.github.io/magnetite/plugins/compatibility.html) explains how plugins are supported, and the [roadmap](https://seladevelopment.github.io/magnetite/contributing/roadmap.html) lists what is left.

## Running a server

Download the zip for your platform from [Releases](https://github.com/SelaDevelopment/magnetite/releases), unzip it into an empty folder and run `start.bat` on Windows or `start.sh` on Linux. Each release branch, such as `ver/26.3`, publishes its own release.

The binary carries the plugin bridge and unpacks it into `libraries` on first start. Settings live in `magnetite.toml`, which the server writes on first start. Plugins go in `plugins`.

## Building from source

You need Rust 1.95, JDK 25, Gradle 9 and the official Minecraft 26.3 server jar from [minecraft.net](https://www.minecraft.net/en-us/download/server).

```sh
git clone https://github.com/SelaDevelopment/magnetite
cd magnetite
cargo xtask extract --jar path/to/server.jar
cargo xtask dist
```

`cargo xtask dist` builds the server for your platform and writes `release/magnetite-<platform>.zip`. `cargo xtask release` builds both platforms, the Linux one in WSL when you build on Windows.

## Documentation

The [Magnetite book](https://seladevelopment.github.io/magnetite/) covers configuration, plugin compatibility, the Rust and Java plugin APIs and the architecture.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first, especially the rule that no Mojang code or data may enter the repository. If Magnetite is useful to you, consider [sponsoring its development](https://github.com/sponsors/rishon).

## License

Magnetite is licensed under [GPL-3.0-only](LICENSE).

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft. This repository contains no Mojang code or data. Each build generates it locally from your own copy of the server jar.
