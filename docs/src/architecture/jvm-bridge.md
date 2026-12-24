# JVM bridge

Magnetite embeds a JDK 25 JVM that hosts paper-api, magnetite-bridge and plugin jars. Rust holds no Java references. Java holds integer handles.

## Bootstrap

1. Rust looks for plugin jars, adapters and own entries in commands.yml and permissions.yml. Without any of them it creates no JVM.
2. Rust loads the JVM library and creates the JVM through JNI with the jvm_args of the config, --enable-native-access and --add-opens for java.lang, javax.crypto and com.sun.crypto.provider. The first lets the bridge change Minecraft classes before they load, and the others let it read the keys of ciphers that plugins make. The [class archive](../getting-started.md#faster-starts) of an earlier start is used when there is one.
3. Rust calls Bootstrap.init once, passing the address of a repr(C) function table.
4. Java builds FFM downcall handles from that table and hands back upcall stubs.
5. The JVM is created on the thread that becomes the Server thread. Other threads enter Java only through the upcall stubs.

## Calls by direction

| Direction | Mechanism | Used for |
|---|---|---|
| Java → Rust, leaf | FFM downcall with critical false | Getters and setters that cannot fire events |
| Java → Rust, everything else | Normal FFM downcall | Bulk copies and anything that can re-enter Java |
| Rust → Java | FFM upcall stubs such as up_event, up_player_moves and up_run_tasks | Event dispatch, batched moves, task runs |
| Rust → Java, worldgen | FFM upcall stub called from worldgen workers | Plugin chunk generators, biome providers and populators |

- Every upcall body catches Throwable. An exception escaping an upcall kills the JVM.
- No Rust lock is held across an upcall.
- Worldgen workers run plugin generators in parallel, like Paper. The old generateChunkData API is synchronized unless the plugin says it is parallel capable. Java copies chunk data in and out, so plugin code never keeps a Rust pointer.
- Block populators run on every noise world, not only plugin generator worlds. A LimitedRegion also shows the block entities and entities generation placed so far, such as structure chests. What a populator adds or changes joins them, is saved with a chunk still in generation, and reaches the game once the chunk is final. ChunkLoadEvent and ChunkPopulateEvent fire for every world.
- Entities in a LimitedRegion are saved data. Common methods read and write it on the worker. Every other method runs on the Server thread on a hidden entity made from the data, and what it changed goes back into the data. No world ever gets the hidden entity, so no spawn event fires for it.
- Biomes are per block, like Paper. ChunkData, the legacy BiomeGrid, LimitedRegion, WorldGeneration and chunk snapshots read and write the block biomes of the chunk, which travel as runs of one biome. A plugin BiomeProvider is asked once per four block cell, like the vanilla biome source, and a block biome write wins over it.
- Menus built with MenuType builders, and menus opened in the world, show as the typed view of their menu type, such as AnvilView or MerchantView. Their typed getters read the open Rust menu and their setters write it, so the values stay right while the menu is open.

## Handles and identity

- Java names an entity by its 32 bit entity id, the same id clients see. Wrappers hold the id and ask Rust for everything else.
- A registry keyed by entity id keeps Java object identity stable. Plugins rely on == and use entities as map keys.
- The wrapper of an entity that is gone behaves like a dead CraftBukkit entity.
- Magnetite holds the wrappers a plugin used lately, so a plugin that keeps only a weak reference does not lose them between two ticks.

## Entity state

Getters such as getLocation call Rust. Rust keeps the hot fields of each entity behind a sequence lock, so readers on other threads never block the tile that owns the entity.

Only the owner writes. An odd sequence means a write is in progress.

```rust,ignore
pub_.seq.store(seq + 1, Relaxed);
fence(Release);
pub_.x.store(x, Relaxed);
pub_.y.store(y, Relaxed);
pub_.z.store(z, Relaxed);
pub_.seq.store(seq + 2, Release);
```

A reader retries until it sees the same even sequence before and after.

## Event flags

- One flag byte per event kind lives in shared memory: HAS_ANY, HAS_LEGACY, NEEDS_RESULT.
- Java updates it when listeners register or unregister.
- Rust reads it before building an event. With no listener, the event costs one byte load.

## ItemStack

| Kind | Behaviour |
|---|---|
| Detached stack | Pure Java |
| Stack from an inventory | Mirror bound to container, slot and modification count. setAmount writes through. |
| Item components | Cross the bridge as network codec bytes |

## Classpath and loading

- Classpath: magnetite-bridge.jar, paper-api and its runtime libraries, shipped in libraries.
- Runtime libraries: Adventure, Gson, Guava, SnakeYAML, bungeecord-chat, Brigadier, SLF4J, Log4j, Netty, ASM, Commons IO, the SQLite and MySQL drivers, json-simple, Commons Lang 2 and 3, Commons Codec and Maven Resolver.
- Both plugin.yml and paper-plugin.yml are supported, including bootstrappers, loaders and lifecycle commands.
- Plugin jars are rewritten at load time with the ClassFile API to:
  - call API types that became interfaces the right way
  - translate the sounds of item components, which were keys in older API versions
  - look up values that are already in a map without locking it

## Java side layout

### Layout

| Package | Holds |
|---|---|
| dev.magnetite.bridge | Bootstrap, NativeTable, Native downcalls, Upcalls, EventFlags, EventKind, ServerThread |
| dev.magnetite.bridge.base | Generated abstract bases, see below |
| dev.magnetite.bridge.server | MagnetiteServer, Dispatcher for upcalls, console, Paper services |
| dev.magnetite.bridge.entity | MagnetitePlayer and the registry keyed by entity id |
| dev.magnetite.bridge.plugin | Plugin loading, class loaders, events, permissions |
| dev.magnetite.bridge.scheduler | Bukkit scheduler, Paper schedulers, async pool |
| dev.magnetite.bridge.logging | JUL handler that feeds the log downcall |
| dev.magnetite.bridge.vanilla | Server objects around Mojang's classes, when those are present |
| dev.magnetite.bridge.net | Netty channels of players and packet hooks |
| dev.magnetite.bridge.api | The services behind the Magnetite Java API |
| dev.magnetite.bridge.world, tile, generator | Worlds, block entities and plugin world generation |
| dev.magnetite.bridge.inventory, registry, nbt, persistence | Items, menus, registries and persistent data |
| dev.magnetite.bridge.bootstrap, lifecycle, command | Paper bootstrappers, lifecycle events and Brigadier commands |
| dev.magnetite.bridge.dialog, map, scoreboard | Dialogs, maps and scoreboards |
| org.bukkit.craftbukkit | The CraftBukkit classes plugins reflect on |

### Generated API bases

- magnetite-apigen reflects over paper-api at build time. The list of interfaces lives in magnetite-bridge/build.gradle.kts.
- Each base implements every method that is still abstract after default methods, and throws UnsupportedOperationException naming the type and method.
- Hand written classes extend a base and override only what Magnetite supports. A new interface method shows up as a throwing stub, never as a compile error.
- Output goes to build/generated/sources/apibase and is compiled into magnetite-bridge.

### Init order

1. Validate the ABI argument, the header version and the header size. Versions 1 to 5 are accepted.
2. Bind every downcall the table version has. Leaf slots use the critical option, so those Rust functions must not block or call into Java.
3. Map the event flag bytes. A null pointer or fewer kinds than the table version needs fails init.
4. Rename the thread to Server thread, install logging, start the server, load and enable plugins.
5. Write the upcall stubs last. Rust reads the upcall slots only after init returns.

### Event flags

| Kind | Bit 1 | Bit 2 | Bit 4 |
|---|---|---|---|
| Join, Quit | Always, the bridge tracks players through these upcalls | Any listener from a plugin without folia-supported | Any listener below MONITOR |
| Move, Chat | Any listener | As above | As above |
| Command | Any PlayerCommandPreprocessEvent listener or any plugin command | As above, plugin commands count as listeners | As above, a plugin command always sets it |
| PreLogin, Login | Any listener | As above | As above |
| TabComplete | Any AsyncTabCompleteEvent or TabCompleteEvent listener, or a plugin command with a completer | As above | As above |
| PluginMessage | Any registered incoming channel | Any channel of a plugin without folia-supported | Never |

- Flags are recomputed after every listener, plugin or command change and again at the end of every up_run_tasks. Only changed bytes are written, with release ordering.
- up_shutdown zeroes every byte.
- Since join and quit always have bit 1, Java always owns the join and quit broadcast.

### Upcall details

| Upcall | Detail |
|---|---|
| up_run_tasks | Runs Bukkit tasks due at the tick, then global region and region scheduler tasks, then entity tasks. The tick is the scheduler clock |
| up_player_join | Reads name and UUID through the downcalls, fires PlayerJoinEvent, broadcasts the final message unless it is null. On a version 1 table it fires the login event first |
| up_player_login | Creates the player and fires PlayerLoginEvent. A denial drops the player again |
| up_commands, up_tab_complete | Keep an answer that did not fit, so the retry under the buffer rule runs no plugin code |
| up_plugin_message | Tracks register and unregister channel lists, then dispatches through the Bukkit Messenger |
| up_player_quit | Fires PlayerQuitEvent, broadcasts, then drops the player and retires its entity tasks |
| up_player_moves | Writes 1 for cancelled moves and never writes 0, so Rust zeroes the array first. A redirected move queues a teleport and counts as cancelled, the teleport wins |
| up_player_chat | Returns 1 after Java broadcast or cancelled the line. Returns 0 only when Java failed, then Rust falls back |
| up_player_command | Accepts the text with or without a slash. Returns 1 when cancelled or a Java command ran, 0 when no Java command matched |

### Downcall details

- player_teleport returns 1, Java treats any value that is not negative as success.
- player_name and online_players return the full length or count even past the capacity. Java retries with a bigger buffer.
- send_message, kick and broadcast carry Adventure Gson JSON.
- Downcalls also come from async pool threads.
- Log lines arrive without timestamps. Plugin lines start with the plugin name in brackets, stack traces follow on new lines.

### System properties

| Property | Default | Meaning |
|---|---|---|
| magnetite.plugins | plugins | Plugins folder |
| magnetite.adapters | adapters | Folder of the adapter jars |
| magnetite.server-dir | none | Folder of server.properties |
| magnetite.level-name | world | Name of the world folder |
| magnetite.proxy | none | Proxy mode |
| magnetite.max-players | 20 | Value of getMaxPlayers |
| magnetite.connection-throttle | none | Milliseconds one address waits between two logins |
| magnetite.vanilla | false | Set when plugins use Minecraft classes and the server jar is there |
| magnetite.ffm.critical | true | Tests set false, since their fake natives re-enter Java |
