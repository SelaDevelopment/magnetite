# Spigot and Paper plugin compatibility

Magnetite runs unmodified Spigot and Paper plugin jars. The Bukkit API classes come from the upstream paper-api artifact. Everything behind them is Magnetite's own implementation.

## Tiers

| Tier | Plugins | Approach |
|---|---|---|
| A | Pure Bukkit, Spigot or Paper API | Supported |
| B | Plugins that declare folia-supported and use the region schedulers | Supported. The tasks of every scheduler and all listeners run on the Server thread, not in parallel yet |
| C | Packet level, plugins that hook the Netty pipeline | A real Netty channel per hooked connection with vanilla handler names. Frames pass through Java only for hooked connections. |
| D | Reflection on org.bukkit.craftbukkit | CraftBukkit-shaped classes, not relocated, with the members plugins actually reflect on |
| E | net.minecraft internals | Mojang's own classes from the server jar, downloaded once the EULA is accepted, around Magnetite's own server objects |

### Tier D details

- The server object is org.bukkit.craftbukkit.CraftServer, a subclass of MagnetiteServer. Plugins derive the CraftBukkit package from it, and plugins that detect a modern Paper server by class name find it.
- org.bukkit.craftbukkit.entity.CraftHumanEntity holds the perm field. Permission plugins replace it, and every permission check of the player reads it again.
- Bukkit hands out a real SimplePluginManager whose paperPluginManager field forwards to the Magnetite plugin manager, like on Paper. Permission data lives in its public permissions, defaultPerms, permSubs and defSubs maps, which permission plugins swap. Plugins that list commands read its commandMap field.
- org.bukkit.craftbukkit.util.CraftMagicNumbers is the UnsafeValues instance and reports data version 5141 and protocol 779. With Mojang's server jar it also converts materials to blocks and items and back.
- Block data extends org.bukkit.craftbukkit.block.data.CraftBlockData, whose getState and fromData convert to Minecraft's block states with that jar. CraftParticle, CraftSound and CraftPotionEffectType convert particles, sounds and potion effects.
- Worlds extend org.bukkit.craftbukkit.CraftWorld. With that jar getHandle returns a level with the dimension, registries, players, blocks, time and seed of the world, so plugins can make entities that exist only in packets.
- Its chunks, sections, biomes and block entities read and write the blocks of the Rust world, and entities added through it join the world. Update flags, neighbor updates and scheduled ticks work as in Minecraft, so world editing plugins run with their own adapters.
- Plugins can read chunk sections from other threads and put new sections into the section array of a chunk. Each tick the server writes the blocks and biomes that differ from what the plugin read. Blocks the server changed in the meantime stay unless the plugin changed the same block. The server computes light and heightmaps and updates the clients.
- Reads from other threads cover the whole chunk. The server answers them between two ticks when it has time, else in the next tick. They fail after 15 seconds without an answer instead of returning air.
- Relighting requests count as done at once because the server lights every changed block.
- Trees, features and structures that a plugin grows through that level can be kept back, as with Paper's block capture, so plugins see the new blocks before they reach the world.
- A plugin can build a second level with Paper's constructor, for example to regenerate a region. The server then makes a temporary world with the same generator and the wanted seed. No plugin sees that world in the world list, and it is deleted when the plugin closes the level.
- Effects, block events, game events and block updates that a plugin sends through that level reach the players and blocks near them.
- Entities extend org.bukkit.craftbukkit.entity.CraftEntity. With that jar getHandle returns a copy of the entity with its current data. Changes made to the copy stay in the copy. Removing the copy removes the entity.
- getMapData of that level returns Minecraft's map data, shared with the server. Plugins may write its colors and send the packets themselves to the players in carriedBy. New viewers get the stored colors from the server, and changes made through setColor are sent to everyone. Every map view starts with an org.bukkit.craftbukkit.map.CraftMapRenderer.
- io.papermc.paper.configuration.Configuration is an empty marker that plugins detecting Paper look for.
- org.bukkit.craftbukkit.entity.CraftPlayer.getHandle returns Magnetite's ServerPlayer. Its connection leads to a Connection holding the Netty channel, which is how packet libraries find a player's connection.
- Paper plugins with paper-plugin.yml load with their bootstrapper, loader and Paper's class loader rules. Brigadier commands registered through lifecycle events run and tab complete.
- Bootstrappers can add and change registry entries such as enchantments, damage types, paintings and songs, fill tags and bring data packs. A pack of a plugin can bring dimensions, biomes, structures and other world generation, like a pack in the datapacks folder.

### Recipes and attributes

- ExactChoice ingredients match the full item without its count, like isSimilar. PredicateChoice ingredients ask the plugin's predicate about each item.
- Attribute modifiers that plugins add to players are saved and restored on join. Transient ones are not.

### Loot tables

- A plugin roll passes every loot context key Paper exposes. Keys the table does not take are dropped, and a missing required key throws as in Paper.
- The java.util.Random of a loot context drives the roll draw by draw, so the same Random gives the same loot as on Paper and ends in the same state.
- LootGenerateEvent fires for every container fill, natural ones and fillInventory alike, after the roll and before the stacks are placed.
- A container nobody opened rolls its loot when a plugin reads or writes one of its slots, walks its iterator or asks whether it is empty. getContents and the search methods show it as stored, without a roll. In a double chest a slot rolls only its own half and getContents rolls both. Chest minecarts and chest boats do not roll for isEmpty.
- A plugin that reads such a container from an event of a tile worker sees it as stored, and the roll waits for the next slot access in the main window.

### Hits and doors

- The damager of EntityDamageByEntityEvent is the entity that dealt the hit, such as the arrow or the lit tnt, and getShooter of a projectile answers inside the hit, damage and death events. A Minecraft projectile that a plugin makes joins with its owner as the shooter. The damage source also names the entity behind it.
- A zombie that breaks a door fires EntityBreakDoorEvent. When a plugin cancels it the door stays and the zombie starts over.

### Tier C details

- Rust offers each new connection to Java before the handshake. Plugins hook it through Paper's ChannelInitializeListenerHolder, written from scratch.
- Hooked connections pass client frames to Java after decryption and decompression, and server frames before compression and encryption.
- The pipeline starts with the vanilla names timeout, legacy_query, splitter, decoder, prepender, encoder and packet_handler. Compression and encryption handlers are added in vanilla positions.
- Every player gets a channel with the vanilla handler names. Its frames skip Java until a plugin adds a handler, then the connection switches to Java at the next packet in each direction, keeping compression and encryption.
- Handlers between the decoder and the encoder see vanilla packet objects for the packet types plugins use, when Mojang's classes are present, and a raw packet with the exact bytes for every other packet.
- A hooked connection that logs in has Minecraft's login listener, and its state follows the login. A plugin can finish the login there with its own profile, disconnect the player or put its own listener in place to get the login packets.
- Only a plugin can skip the account check, and only before the server gets the first login packet. Bans, the whitelist, the player limit and the login events still apply. With Velocity forwarding turned on these players are refused.
- A plugin can hold the login back, ask the client for its key, check the account itself and then let the login go on. The key reaches Rust through setEncryptionKey of the connection or through cipher handlers that the plugin puts in front of splitter and prepender. Rust encrypts from the next packet on in each direction.
- The login follows Minecraft 26.4.1, which has a sessionKeyExchange field in place of the old challenge, and a key and a first register for each direction. A plugin that sets sessionKeyExchange, the requested name and the state KEY on the login listener and sends the key packet can leave the rest to the listener, which checks the account with Mojang.
- A key counts only during the login, once for each direction and with exactly 16 bytes. Other keys are refused, and the player does not get in. In online mode a player whose connection a plugin encrypted before the key exchange is refused unless the plugin also vouches for the account.
- A plugin that translates packets can agree on other keys with an older client while the server runs its own key exchange. It has to encrypt both directions, and the server then leaves the encryption to it. The account check still runs.
- A plugin can replace the session service in the services field of the Minecraft server. Account checks then go through that service instead of straight to Mojang.
- An address that a plugin sets on the connection before the login counts as the address of the player. A player id and a skin that it sets there count when the server runs without account checks and without a proxy.
- A handler error ends the connection with the vanilla disconnect message.

### Tier E details

- When a plugin uses Minecraft classes and eula.txt says eula=true, the server downloads Mojang's server jar on first start, checks its hash and unpacks it into libraries/minecraft. It is never shipped with Magnetite. Plugins then get Mojang's own classes, so every packet, text component, item and registry behaves like vanilla.
- Magnetite keeps its own from-scratch MinecraftServer, DedicatedServer, ServerPlayer, Connection, connection listener and packet listeners, which front the Rust world. They extend the vanilla classes, so packet-level plugins hook player connections and send packets like on Paper.
- Hooked connections decode only the packet types that plugins name, with the vanilla codecs. Other frames stay raw bytes. Plugins that look packets up by name or walk the protocol get every type.
- Without eula=true, or when the download fails, these plugins still load. They see only the server objects with their channels, and one warning names them and points to eula.txt.
- The world and its entities run in Rust, so of an entity class that a plugin writes itself only the methods listed under [what does not work yet](#what-does-not-work-yet) run.

### authlib

- Mojang's authlib is never shipped. On first start with plugins on, the server downloads the version the supported release uses from Mojang's library server, checks its hash and puts it in libraries.
- Player profiles, skull meta and placed heads then hand plugins authlib GameProfile objects like Paper, with signed skins. Without it the server still starts with a warning, and CraftPlayer getProfile throws.

### Adapters folder

- The server creates an adapters folder next to plugins, set by adapters_dir in magnetite.toml. It holds community adapter jars only, such as a platform adapter for a world editor.
- Adapter jars load with the plugins as one set, so depend, softdepend and class sharing work both ways. Their data folders sit in the plugins folder.
- Anything in the folder that is not a jar is ignored with a warning.

### Bytecode rewriting

- Plugin classes are defined through the ClassFile API. Calls that name an API type as a class, while paper-api now declares it as an interface, such as Biome and Sound, are turned into interface calls. Plugins that call Biome.values need this.
- Sounds of item data components were keys in the API until 26.3 and are Sound objects since 26.4. Calls of older plugins are translated both ways.
- Constants that have a new name are found under their old one, such as EntityType.DROPPED_ITEM, Enchantment.DURABILITY and Attribute.GENERIC_MAX_HEALTH, in code and through valueOf. Moved classes and changed return types are translated too, and Material.values leaves out the numbered materials.
- Plugin class loaders search their own jar, then declared dependencies, then every other plugin with a warning, like Paper does for plugin.yml plugins. A plugin finds the classes of an API plugin it does not declare this way.

## What works

- Plugins written against the Bukkit, Spigot and Paper APIs, including permission, economy, chat, teleport and world management plugins, and plugins that add commands, menus and custom items.
- Plugins that read and write persistent data containers, config files and databases through the drivers Paper ships.
- World editing plugins, including those that edit chunk sections from other threads, with the limits listed below.
- Plugins that register world generators and create or unload worlds at run time. A world where an event is running cannot unload until the event is over, and unloadWorld throws then.
- Packet libraries and tab list or scoreboard plugins that hook the Netty pipeline, through tier C and, with the EULA accepted, Mojang's own classes in tier E.
- Plugins that declare plugin.yml libraries, which are downloaded on first start.
- Protocol translation plugins that sit in the connection pipeline, so older clients can join.

The real plugin tests live in the Java bridge tests, which load every jar of the plugin cache together. See [Testing](../contributing/testing.md).

## What does not work yet

- Every event that Paper sends is connected, and the blocks, entities and items that send it on Paper were compared one by one. A rare cause can still be missing. The few that Paper never sends either are listed under [events that never fire](missing-events.md).
- World editing plugins that edit from other threads set, copy, paste, undo and load schematics like on Paper. They also regenerate regions and grow forests, features and structures.
- Plugins can make Minecraft entities and players of their own and show them to clients with packets, as NPC plugins do. Private Minecraft members that a plugin's code names are opened before it loads.
- Plugins can add Minecraft's own entities to the world. An entity class that a plugin writes itself joins as an entity of its type that Rust moves. The tick method of the class runs each tick at the place of that entity, and what it changes of the place, the velocity, the health and the removal reaches the world. The methods for being hurt, killed, dying, being removed and invulnerable also run, as do those for clicks, the touch of players, pushes, riding, strikes, the ranged attack and the ambient, hurt and death sounds with their volume and pitch. The parent method then does what the server does for the type, and a method that throws is logged once while the entity does the usual instead.
- The goals and targets such a class registers replace those of its type. Rust keeps running the ones that a mob of the type with the same data has too, and the others run in the plugin. What they ask of the navigation, the look, move and jump controls, the target and the item in use reaches the mob, also when a plugin asks outside of a goal.
- Other methods that such a class overrides are not called, and neither are the brain, navigation and control classes it makes. The parent method of a ranged attack shoots what the type shoots a moment after it was called, and the side heads of a wither shoot without asking. The parent method of a click answers pass and those of a ride and a strike answer true before the server did it, and a class cannot keep its entity from being removed. The plugin has to be there when the server starts, and an entity that loads again with its chunk or changes its world is a normal one.
- Until eula=true is set, plugins that use Minecraft classes run without them, and the server logs one warning that names them.
- Plugins can take over the login of a player, so a plugin can let players without a Java account join. They can also run the key exchange and the encryption of a login themselves. A plugin that brings its own cipher library for this has to give the connection the plain key, because Rust runs the encryption and can only read the key out of the ciphers of Java.
- Plugins without an api-version in plugin.yml, or with one below 1.13, use the numbered blocks and items with their data values, like on Paper. A block or item that never had a number shows as air to them.
- Minecraft's own classes tell a plugin whether a block or fluid tick is scheduled, but not whether it runs within the current tick.
- Entities a world generator places through LimitedRegion can ride each other. They cannot act on the world and its players until their chunk is ready.

## Bridge coverage

The ABI is described on the [JVM bridge ABI](../architecture/jvm-abi.md) page.

- **Events:** blocks, interaction, items, inventories and crafting, furnaces and hoppers, entities and damage, spawning, explosions, death with editable drops, chat, commands, worlds, portals and chunks. Each one fires only when a plugin listens. The few that Paper never sends either are listed under [events that never fire](missing-events.md).
- **Worlds:** world, world_nether and world_the_end, with block data and properties, block states with inventories and sign text, drops, game rules and the world border.
- **Entities:** players and live mobs with health, targets, equipment, names, AI, teleport and removal.
- **Items:** full ItemMeta through the item components, including persistent data containers and the typed metas.
- **Menus:** Bukkit inventories open as real menus, with click cancelling. Every MenuType builder works, and open menus show as typed views such as AnvilView, FurnaceView and MerchantView.
- **Commands:** plugin commands in the command tree with tab completion.
- **Reloading:** /bukkit:reload confirm disables every plugin, loads the jars again and enables them. /reload only loads data packs again. Both work as on Paper.
- **Accounts:** ops, whitelist and bans in the vanilla files.

Plugin.yml libraries are resolved with maven-resolver. Rust keeps usercache.json like vanilla, and plugin name lookups use it and, in online mode, Mojang's profile API.

## Reporting a broken plugin

Include:

- plugin name and version
- the full stack trace, including the watchdog dump if there was one
- whether the plugin declares folia-supported
