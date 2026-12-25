# Reference

The API code is the source of truth. This book explains it; the generated docs list every item.

## Rust API

```sh
cargo doc -p magnetite-api --open
```

For the whole workspace:

```sh
cargo doc --workspace --no-deps --open
```

## Java API

```sh
gradle -p java javadoc
```

Output lands in each module's build/docs/javadoc folder. The dev.magnetite.api Javadoc links to the paper-api Javadoc for Bukkit and Paper types.

## This book

```sh
mdbook build docs
mdbook serve docs --open
```

## Versions

| | |
|---|---|
| Minecraft | 26.4.1 |
| Protocol | 779 |
| Data version | 5141 |
| Rust toolchain | 1.95 |
| JDK | 25 |
| API revision | 6 |
