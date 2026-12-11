# Introduction

Magnetite is a Minecraft Java Edition server written from scratch in Rust.

Magnetite is in active development and is not ready for production. See the [roadmap](contributing/roadmap.md) for what works and what remains.

## Goals

1. **Run unmodified Spigot and Paper plugins.** This comes first.
2. **Scale out.** Each world ticks on many threads, so one instance holds thousands of players.
3. **Own the code.** Protocol, networking, worlds and storage are written in Rust. The vanilla jar is only a reference and a data source.

## Where to start

| You are | Read |
|---|---|
| Server admin | [Getting started](getting-started.md), [Compatibility](plugins/compatibility.md) |
| Plugin author | [Threading rules](plugins/threading-rules.md), then the Rust API or Java API part |
| Contributor | [Architecture overview](architecture/overview.md), then [Contributing](contributing/legal.md) |
