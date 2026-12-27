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
- The build stops with a clear message when generated is missing. Tests that need the comparison files skip without them.

## Third-party code

| Component | License | Use |
|---|---|---|
| paper-api | GPL-3.0 and MIT | Bukkit API classes for Java plugins |
| Netty | Apache-2.0 | Bundled for the tier C Channel facade |
| SQLite JDBC | Apache-2.0 | Database driver Paper also ships for plugins |
| MySQL Connector/J | GPL-2.0 with the Universal FOSS Exception | Database driver Paper also ships for plugins |
| Commons Lang 2 and json-simple | Apache-2.0 | Utility classes Paper also ships for older plugins |
| Commons Lang 3 and Commons Codec | Apache-2.0 | Libraries Mojang's server classes need |
| SLF4J | MIT | Logging API plugins use |
| Log4j | Apache-2.0 | Logging that plugins filter and extend, as on Paper |
| ASM | BSD-3-Clause | Library Paper also ships and plugins use |
| Commons IO | Apache-2.0 | Library Paper also ships and plugins use |
| Maven Resolver | Apache-2.0 | Downloads the libraries plugins declare |
| GeantyRef | Apache-2.0 | Library Paper also ships and plugins use |
| Plexus Utils and Plexus XML | Apache-2.0 | Utility classes the Maven libraries need |
| Vineflower | Apache-2.0 | Decompiler run by the decompile task |
| mimalloc | MIT | Global allocator of release builds |
| zstd | MIT or Apache-2.0, zstd itself BSD | Compresses the plugin bridge inside release builds |

## Tier E server objects

- Magnetite's MinecraftServer, DedicatedServer, ServerPlayer, Connection and listener classes are written from scratch. Never copy code, bytecode or decompiled source into them.
- Only class and member names may match Mojang's mappings, and only for members plugins actually use. Never add a mappings file, a name dump or a full class mirror.
- No code for named plugins. A server object serves every plugin that uses that member.
- Each of these files starts with a comment saying it is Magnetite's own class and not Mojang code.

## Server jar

- Mojang's server jar is never committed, bundled or embedded. A release build fails if Minecraft or DataFixerUpper classes are found in the bundle.
- The server downloads it only when a plugin uses Minecraft classes and eula.txt says eula=true, with the URL, SHA-1 and size the version manifest of the supported release lists.
- It is unpacked on the operator's machine into libraries/minecraft. The jar signature is removed there so Magnetite's server objects can share its packages. While Minecraft's level class loads, the bridge adds a field for the Bukkit world to it in memory. The classes the bridge changed and the class archive stay on that machine in libraries/.magnetite-cache, where they make later starts faster. They are never shipped.

## authlib

- Mojang's authlib is never committed, bundled or embedded. A release build fails if a copy is found in the bundle.
- The server downloads it on first start from Mojang's library server, with the version and hash the version manifest of the supported release lists.
- The bridge compiles against it as a compile-only dependency from the same server.
