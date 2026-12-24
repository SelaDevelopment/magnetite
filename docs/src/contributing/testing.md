# Testing

CI runs these commands, and they must pass before a pull request merges.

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

The world generation, chunk generation and light crates are tested in release mode because their tests are too slow in debug. `cargo xtask java` builds the plugin bridge the JVM tests start.

The workspace builds only after `cargo xtask extract`. On your machine a test prints a note and skips when the [vanilla fixtures](#vanilla-fixtures) or the plugin bridge is missing. CI makes both first and sets `MAGNETITE_REQUIRE_FIXTURES=1`, which turns every such skip into a failure. Set it yourself to be sure nothing was left out.

## Kinds of tests

| Kind | Where | Covers |
|---|---|---|
| Unit | Every crate | Codecs, NBT, text, positions, API data types |
| Oracle | Protocol, worldgen, light, loot and random crates | Output compared with data extracted from the vanilla jar |
| Property | magnetite-lattice, proptest | Lease and phase invariants |
| Concurrency | magnetite-entity, loom | Sequence locks |
| JVM | magnetite crate | Starts the real Java bridge, each test in its own child process |
| Java bridge | java/magnetite-bridge, Gradle | The bridge and the Bukkit implementation |

## Vanilla fixtures

```sh
cargo xtask fixtures
```

Writes every vanilla comparison file the oracle tests read into generated/oracle: world generation, light, loot, mob paths, random sequences, chunk packets, the codec fixtures and the round trip verdicts. Run it after `cargo xtask extract`, and again after a Minecraft update. The dumps run in three processes, `--jobs` changes that. Use fewer jobs when memory is short, as each process is a JVM of its own.

## Codec oracle

```sh
cargo xtask oracle
```

1. The Java harness encodes chosen packets with vanilla's StreamCodecs.
2. The fixture holds the exact bytes of each packet by name.
3. Rust builds the same packets, encodes them and requires byte equality.

Fixtures live in generated and are rebuilt locally. Oracle tests skip when they are missing.

## Vanilla round trip

```sh
cargo xtask roundtrip
```

1. Every packet module adds samples with valid values.
2. Rust checks each sample decodes and encodes back to the same bytes.
3. Vanilla decodes each sample, encodes it again and must produce the same bytes.
4. Verdicts land in generated/oracle/main/result.json and cargo test reports any rejected sample.

A new packet is done when its samples pass this check.

## Live vanilla comparisons

The ignored redstone timing test drives a real vanilla server. Point it at a vanilla server jar of the supported version. It skips when the variable is not set.

```sh
MAGNETITE_VANILLA_JAR=path/to/server.jar cargo test -p magnetite-block --lib matches_vanilla_tick_by_tick -- --ignored
```

## Lattice property tests

- Random pairs of tiles with the same color never share a chunk in their leases.
- Every random chunk has one owner, and the lease of that tile covers it.
- A unit test checks that chunk access outside a lease returns OutOfLease.
- A debug build also checks the per-chunk lease epoch on every access.

## loom

```sh
RUSTFLAGS="--cfg loom" cargo test --release -p magnetite-entity
```

Model checks every interleaving of the sequence lock writer and readers.

## JVM tests

JVM tests in the magnetite crate load the bridge bundle from java/magnetite-bridge/build/bundle. A JVM cannot be restarted inside one process, so each test runs in its own child process. Build the bundle with `cargo xtask java` first.

## Java bridge tests

```sh
gradle -p java :magnetite-bridge:test :magnetite-bridge:testVanilla
```

The second task runs the tests that need Mojang's classes.

## Sample native plugin

examples/hello-plugin is a workspace member, so clippy and the workspace tests keep it building against magnetite-api.

## Bots and load

Bot joins and load tests use a separate external tool, not the tests in this repository.

## Docs

```sh
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
gradle -p java javadoc
mdbook build docs
```

All three must be clean.
