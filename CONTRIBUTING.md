# Contributing to Magnetite

Please read this before opening a pull request.

## Ground rules

- **No Mojang code or data.** `generated` and `reference` stay on your machine and are git ignored. See the [legal rules](docs/src/contributing/legal.md).
- **Write your own code.** Read the decompiled source to understand how vanilla behaves, then write your own structure and names. No line by line translation, and no copied code, comments or data files.
- **Plugins come first.** The Bukkit, Spigot and Paper API and its events have to work as documented. Vanilla details that no plugin can notice do not need a match.

## Setup

1. Install Rust 1.95, JDK 25 and Gradle 9.
2. Download the Minecraft 26.4.1 server jar from minecraft.net.
3. Generate the vanilla data with `cargo xtask extract --jar path/to/server.jar`.
4. Generate the vanilla comparison files with `cargo xtask fixtures`. The tests that need them skip without them, but CI runs them.
5. Optionally run `cargo xtask decompile` for a local reference source.

To move the project to a new Minecraft version, follow [updating Minecraft](docs/src/contributing/updating-minecraft.md).

## Before you push

```sh
cargo xtask java
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo xtask roundtrip
cargo test --workspace --exclude magnetite-worldgen --exclude magnetite-chunkgen --exclude magnetite-light
cargo test --release -p magnetite-worldgen -p magnetite-chunkgen -p magnetite-light
gradle -p java :magnetite-bridge:test :magnetite-bridge:testVanilla
mdbook build docs
```

CI runs these commands. The [testing guide](docs/src/contributing/testing.md) covers the oracle tests and the vanilla comparisons.

## Code style

- Zero warnings, dead code included. Fix lints instead of hiding them with `allow` attributes.
- Code comments are short plain sentences without markup. They say what the code does and leave out which vanilla or Paper method it follows.
- Per-tick work stays proportional to what changed. No full world scans each tick.
- Read the [architecture docs](docs/src/architecture/overview.md) before changing threading or the tick phases.

## Pull requests

- Keep one topic per pull request.
- Describe what changed and how you tested it.
- Link the issue it fixes.

By contributing you agree that your work is licensed under GPL-3.0-only.
