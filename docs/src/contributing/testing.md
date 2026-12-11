# Testing

CI runs these commands, and they must pass before a pull request merges.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --exclude magnetite-testbot --exclude magnetite-worldgen --exclude magnetite-chunkgen --exclude magnetite-light
cargo test --release -p magnetite-worldgen -p magnetite-chunkgen -p magnetite-light
gradle -p java :magnetite-bridge:test
mdbook build docs
```

The world generation, chunk generation and light crates are tested in release mode because their tests are too slow in debug. Tests that need extracted vanilla data skip when generated is missing.

## Kinds of tests

| Kind | Where | Covers |
|---|---|---|
| Unit | Every crate | Codecs, NBT, text, positions, API data types |
| Oracle | Protocol, worldgen, light, loot and random crates | Output compared with data extracted from the vanilla jar |
| Property | magnetite-lattice, proptest | Lease and phase invariants |
| Concurrency | magnetite-entity, loom | Sequence locks and the escape queue |
| JVM | magnetite crate | Starts the real Java bridge, each test in its own child process |
| Java bridge | java/magnetite-bridge, Gradle | The bridge and the Bukkit implementation |
| End to end | magnetite-testbot | Bot clients against an in-process server, not run in CI |

## Codec oracle

```sh
cargo xtask oracle
```

1. The Java harness encodes chosen packets with vanilla's StreamCodecs.
2. Fixtures hold the field values and the exact bytes.
3. Rust decodes, compares fields, re-encodes and requires byte equality.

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

Some ignored tests drive a real vanilla server, such as the redstone timing check and the entity save round trip. Point them at a vanilla 26.3 server jar. They skip when the variable is not set.

```sh
MAGNETITE_VANILLA_JAR=path/to/server.jar cargo test -p magnetite-block --lib matches_vanilla_tick_by_tick -- --ignored
```

## Lattice property tests

- Random active tile sets, random geometries that satisfy 2M ≤ T.
- Assert no two same-color leases share a chunk.
- Assert every chunk access outside a lease returns OutOfLease.
- A debug build also checks the per-chunk lease epoch on every access.

## loom

```sh
RUSTFLAGS="--cfg loom" cargo test --release -p magnetite-entity
```

Model checks every interleaving of the sequence lock writer and readers.

## JVM tests

JVM tests in the magnetite crate load the bridge bundle from java/magnetite-bridge/build/bundle and a test plugin. A JVM cannot be restarted inside one process, so each test runs in its own child process. When the bundle is missing the test prints a message and skips. Run `cargo xtask java` to build it.

## Java bridge tests

```sh
gradle -p java :magnetite-bridge:test
```

## End to end tests

magnetite-testbot starts a server in the test process in offline mode and drives headless bot clients against it. Its tests are grouped by topic, such as join, survival, mobs, commands, vehicles and dimensions, one file per topic in crates/magnetite-testbot/tests.

CI does not run them. They start real servers and use a lot of memory, so run the files for the area you changed one at a time.

```sh
cargo test -p magnetite-testbot --test survival
```

The suite includes:

- the native Rust plugin test, which builds fixtures/hello-plugin
- the plugin tests, which need the bridge bundle (see below)
- the gameplay suites

Load testing uses a separate external tool, not this suite.

### Running the plugin harness

1. Build the bridge with `gradle -p java :magnetite-bridge:bundle`.
2. Run the plugin test files of magnetite-testbot, or `gradle -p java :magnetite-bridge:test` for the Java side harness.

## Docs

```sh
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
gradle -p java javadoc
mdbook build docs
```

All three must be clean.
