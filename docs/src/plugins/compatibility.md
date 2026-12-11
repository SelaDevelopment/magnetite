# Compatibility

Magnetite runs unmodified Spigot and Paper plugin jars. The Bukkit API classes come from the upstream paper-api artifact. Everything behind them is Magnetite's own implementation.

## Tiers

| Tier | Plugins | Approach |
|---|---|---|
| A | Pure Bukkit, Spigot or Paper API | Supported |
| B | Plugins that declare folia-supported and use the region schedulers | Supported, runs in parallel on workers |
| C | Packet level, plugins that hook the Netty pipeline | A real Netty channel per hooked connection with vanilla handler names. Frames pass through Java only for hooked connections. |
| D | Reflection on org.bukkit.craftbukkit | CraftBukkit-shaped classes, not relocated, with the members plugins actually reflect on |
| E | net.minecraft internals | Best-effort shadow NMS facades from our own definitions |

### Tier D details

- The server object is org.bukkit.craftbukkit.CraftServer, a subclass of MagnetiteServer. Plugins derive the CraftBukkit package from it, and plugins that detect a modern Paper server by class name find it.
- org.bukkit.craftbukkit.entity.CraftHumanEntity holds the perm field. Permission plugins replace it, and every permission check of the player reads it again.
- Bukkit hands out a real SimplePluginManager whose paperPluginManager field forwards to the Magnetite plugin manager, like on Paper. Permission data lives in its public permissions, defaultPerms, permSubs and defSubs maps, which permission plugins swap. Plugins that list commands read its commandMap field.
- org.bukkit.craftbukkit.util.CraftMagicNumbers is the UnsafeValues instance and reports data version 5023 and protocol 777.
- io.papermc.paper.configuration.Configuration is an empty marker that plugins detecting Paper look for.
- org.bukkit.craftbukkit.entity.CraftPlayer.getHandle returns a ServerPlayer facade. Its connection leads to a Connection holding the Netty channel, which is how packet libraries find a player's connection.
- Paper plugins with paper-plugin.yml load with their bootstrapper, loader and Paper's class loader rules. Brigadier commands registered through lifecycle events run and tab complete.

### Recipes and attributes

- ExactChoice ingredients match the full item without its count, like isSimilar. PredicateChoice is not supported yet.
- Attribute modifiers that plugins add to players are saved and restored on join. Transient ones are not.

### Tier C details

- Rust offers each new connection to Java before the handshake. Plugins hook it through Paper's ChannelInitializeListenerHolder, written from scratch.
- Hooked connections pass client frames to Java after decryption and decompression, and server frames before compression and encryption.
- The pipeline starts with the vanilla names timeout, legacy_query, splitter, decoder, prepender, encoder and packet_handler. Compression and encryption handlers are added in vanilla positions.
- Every player gets a channel with the vanilla handler names. Its frames skip Java until a plugin adds a handler, then the connection switches to Java at the next packet in each direction, keeping compression and encryption.
- Handlers between the decoder and the encoder see packet objects for clientbound play packets with a facade, and a raw packet with the exact bytes for every other packet.
- A handler error ends the connection with the vanilla disconnect message.

### Tier E details

- Facades are written from scratch and carry only the class and member names plugins look up. There is no Mojang code, bytecode or mappings file, and no code for named plugins. Every plugin runs through the same general API.
- MinecraftServer, its connection listener with the open connections, Connection with its channel and send, and ServerPlayer with its connection let packet-level plugins hook player connections like on Paper.
- Chat components, identifiers, scoreboard and team packets, player info, tab list, entity data and boss event packets are facades too. A plugin builds them and sends them through the player connection, and Rust sends the real packet.
- Plugins that need a mirror of every vanilla packet and protocol class, or that subclass server entities, stay out of reach.

### authlib

- Mojang's authlib is never shipped. On first start with plugins on, the server downloads the version 26.3 uses from Mojang's library server, checks its hash and puts it in libraries.
- Player profiles, skull meta and placed heads then hand plugins authlib GameProfile objects like Paper, with signed skins. Without it the server still starts with a warning, and CraftPlayer getProfile throws.

### Adapters folder

- The server creates an adapters folder next to plugins, set by adapters_dir in magnetite.toml. It holds community adapter jars only, such as a platform adapter for a world editor.
- Adapter jars load with the plugins as one set, so depend, softdepend and class sharing work both ways. Their data folders sit in the plugins folder.
- Anything in the folder that is not a jar is ignored with a warning.

### Bytecode rewriting

- Plugin classes are defined through the ClassFile API. Calls that name an API type as a class, while paper-api now declares it as an interface, such as Biome and Sound, are turned into interface calls. Plugins that call Biome.values need this.
- Plugin class loaders search their own jar, then declared dependencies, then every other plugin with a warning, like Paper does for plugin.yml plugins. A plugin finds the classes of an API plugin it does not declare this way.

## What works

- Plugins written against the Bukkit, Spigot and Paper APIs, including permission, economy, chat, teleport and world management plugins, and plugins that add commands, menus and custom items.
- Plugins that read and write persistent data containers, config files and databases through the drivers Paper ships.
- Plugins that register world generators and create or unload worlds at run time.
- Packet libraries and tab list or scoreboard plugins that hook the Netty pipeline, through the tier C and tier E facades.
- Plugins that declare plugin.yml libraries, which are downloaded on first start.
- Protocol translation plugins that sit in the connection pipeline, so older clients can join.

The real plugin tests live in magnetite-testbot and in the Java bridge tests, which load every jar of the plugin cache together. See [Testing](../contributing/testing.md).

## What does not work yet

- World editing plugins read block properties and biomes only through their own platform adapter. Selections and entity commands work, but block and biome edits need a community adapter in the adapters folder.
- Plugins that subclass server entities through net.minecraft, or that need a mirror of every vanilla packet and protocol class, stay out of reach of the tier E facades.
- Some plugins log one warning about Mojang classes they cannot load.
- PredicateChoice recipe ingredients are not supported.

## Bridge coverage

The ABI is described on the [JVM bridge ABI](../architecture/jvm-abi.md) page.

- **Events:** blocks, interaction, items, inventories and crafting, furnaces and hoppers, entities and damage, spawning, explosions, death with editable drops, chat, commands, worlds, portals and chunks. Each one fires only when a plugin listens.
- **Worlds:** world, world_nether and world_the_end, with block data and properties, block states with inventories and sign text, drops, game rules and the world border.
- **Entities:** players and live mobs with health, targets, equipment, names, AI, teleport and removal.
- **Items:** full ItemMeta through the item components, including persistent data containers and the typed metas.
- **Menus:** Bukkit inventories open as real menus, with click cancelling.
- **Commands:** plugin commands in the command tree with tab completion.
- **Accounts:** ops, whitelist and bans in the vanilla files.

Plugin.yml libraries are resolved with maven-resolver. Rust keeps usercache.json like vanilla, and plugin name lookups use it and, in online mode, Mojang's profile API.

## Reporting a broken plugin

Include:

- plugin name and version
- the full stack trace, including the watchdog dump if there was one
- whether the plugin declares folia-supported
