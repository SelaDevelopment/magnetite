# Legal rules

Magnetite is GPL-3.0-only. It must never contain Mojang code or data.

## Never commit

| Path | Contents | Why |
|---|---|---|
| generated | Extracted vanilla data, the unpacked server jar, oracle fixtures | Mojang data |
| reference | Decompiled vanilla source | Mojang code |

Both are in .gitignore. Every contributor regenerates them locally from their own jar.

## Using the decompiled reference

- **Allowed:** reading it to understand behaviour, packet layouts, edge cases and ordering.
- **Allowed:** checking our behaviour against it, and naming the vanilla class in a review.
- **Not allowed:** line-by-line translation into Rust or Java.
- **Not allowed:** copying code, comments, string tables or data files into the repository.

Write the Rust from your understanding of the behaviour, with your own structure and names.

## Data at build time

- Registries, block states, packet ids and similar data come from generated at build time.
- Code generated from it is written to the build output, never into the source tree.
- Tests that need vanilla data skip with a clear message when generated is missing.

## Third-party code

| Component | License | Use |
|---|---|---|
| paper-api | GPL-3.0 and MIT | Bukkit API classes for Java plugins |
| Netty | Apache-2.0 | Bundled for the tier C Channel facade |
| SQLite JDBC | Apache-2.0 | Database driver Paper also ships for plugins |
| MySQL Connector/J | GPL-2.0 with the Universal FOSS Exception | Database driver Paper also ships for plugins |
| Vineflower | Apache-2.0 | Decompiler run by the decompile task |
| mimalloc | MIT | Global allocator of release builds |
| zstd | MIT or Apache-2.0, zstd itself BSD | Compresses the plugin bridge inside release builds |

## Tier E facades

- Facades are written from scratch. Never copy code, bytecode or decompiled source into them.
- Only class and member names may match Mojang's mappings, and only for members plugins actually look up. Never add a mappings file, a name dump or a full class mirror.
- No code for named plugins. A facade serves every plugin that uses that member.
- Each facade file starts with a comment saying it is a from-scratch compatibility facade.

## authlib

- Mojang's authlib is never committed, bundled or embedded. A release build fails if a copy is found in the bundle.
- The server downloads it on first start from Mojang's library server, with the version and hash the 26.3 version manifest lists.
- The bridge compiles against it as a compile-only dependency from the same server.
