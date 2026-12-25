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
- Spigot and Paper plugins run unmodified on a Server thread, next to a world that ticks in parallel.
- Plugins can also be written against a native Rust API.
- Packets are encoded once per broadcast and batched per tile.

## Status

Magnetite is in active development, so make sure to back up your worlds and server files before running it, just in case.

<table>
  <tr><td>Minecraft</td><td>Java Edition 26.4.1, protocol 779, data version 5141</td></tr>
  <tr><td>Gameplay</td><td>Survival, the Nether and the End, mobs, villagers, raids, redstone, nearly the full command set and data packs</td></tr>
  <tr><td>Plugins</td><td>Permission, economy, chat, world management and packet level plugins work. World editors work, including regenerating regions and growing trees and features</td></tr>
  <tr><td>Proxies</td><td>Velocity, BungeeCord and the PROXY protocol</td></tr>
</table>

The [compatibility page](https://magnetite.rishon.systems/plugins/compatibility.html) explains how plugins are supported.

## Running a server

Download the zip for your platform from the [download page](https://magnetite.rishon.systems/download/), unzip it into an empty folder and run `start.bat` on Windows or `start.sh` on Linux. Every push to a version branch, such as `ver/26.4.1`, publishes the next numbered build of that version once all checks pass, and the newest 10 builds of each version can be downloaded.

The binary carries the plugin bridge and unpacks it into `libraries` once you accept the EULA in `eula.txt`. Settings live in `magnetite.toml`, which the server writes on first start. Plugins go in `plugins`.

## Building from source

You need Rust 1.95, JDK 25, Gradle 9 and the official Minecraft 26.4.1 server jar from [minecraft.net](https://www.minecraft.net/en-us/download/server).

```sh
git clone https://github.com/SelaDevelopment/magnetite
cd magnetite
cargo xtask extract --jar path/to/server.jar
cargo xtask dist
```

`cargo xtask dist` builds the server for your platform and writes `release/magnetite-<platform>.zip`. `cargo xtask release` builds both platforms, the Linux one in WSL when you build on Windows.

## Documentation

The [Magnetite book](https://magnetite.rishon.systems/introduction.html) covers configuration, plugin compatibility, the Rust plugin API, the Java API and the architecture.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) first, especially the rule that no Mojang code or data may enter the repository. If Magnetite is useful to you, consider [sponsoring its development](https://github.com/sponsors/rishon).

## License

Magnetite is licensed under [GPL-3.0-only](LICENSE).

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft. This repository contains no Mojang code or data. Each build generates it locally from your own copy of the server jar.
