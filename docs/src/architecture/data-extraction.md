# Data extraction

Vanilla data is extracted from your local 26.4.1 jar at build time. Nothing extracted is committed.

```sh
cargo xtask extract --jar <path-to-26.4.1-jar>
```

## Pipeline

```text
26.4.1 bundler jar
  ├─ vanilla data generator ──► generated/vanilla   reports and the vanilla data pack
  ├─ unpack inner server jar ─► generated/lib       local only, for compiling the extractor
  ├─ magnetite-extractor ─────► generated/          network registry payloads, block, entity, item data
  └─ codec oracle ────────────► generated/extracted command trees per permission level
                                     │
                     magnetite-data build.rs ──► Rust tables
```

## Step 1: data generator

Runs vanilla's own generator from the bundler:

```sh
java -DbundlerMainClass=net.minecraft.data.Main -jar <jar> --reports --server --output generated/vanilla
```

Produces blocks.json, registries.json, packets.json with ids per state, commands.json, items.json, datapack.json and the vanilla data pack. The extract step then unpacks the structure templates and the English language file from the inner jar into the same folder.

## Step 2: magnetite-extractor

A Java program compiled against the inner jar. It boots vanilla's registries and dumps what the reports lack:

| Output | Contents |
|---|---|
| Network registry payloads | Exactly what vanilla sends in ClientboundRegistryDataPacket, plus tags and the core known pack |
| Blocks | Hardness, resistance, friction, light, collision shapes, flags |
| Entity types | Size, tracking range, update interval, entity data accessor ids |
| Items and the rest | Component defaults, sounds, particles, game rules |
| Loot parameter sets | Required and allowed context keys of every loot table type |
| World data | Redstone data, map colors, point of interest types and the shapes older versions used |

The magnetite-data build compares the version, protocol and data version of the extracted jar with the root `Cargo.toml` and stops with a hint when they differ.

## Step 3: codegen

- magnetite-data's build script turns generated data into Rust tables.
- Without generated data the build fails with a message to run the extract step.

## Codec oracle

```sh
cargo xtask oracle
```

1. A Java harness builds packets with chosen field values.
2. It encodes them through vanilla's own StreamCodecs into a fixture of named byte strings.
3. Rust tests build the same packets, encode them and require byte equality.

The fixtures live under generated and are rebuilt locally. `cargo xtask fixtures` writes these and every other vanilla comparison file the tests read. See [Testing](../contributing/testing.md).

## Decompiled reference

```sh
cargo xtask decompile
```

Writes readable source to the git-ignored reference directory with Vineflower. It is for reading only. See [Legal rules](../contributing/legal.md).
