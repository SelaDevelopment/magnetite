# JVM bridge

Magnetite embeds a JDK 25 JVM that hosts paper-api, magnetite-bridge and plugin jars. Rust holds no Java references. Java holds integer handles.

## Bootstrap

1. The jni crate, with its invocation feature, creates the JVM with the jvm_args of the config, --enable-native-access and --add-opens for java.lang, which lets the bridge change Minecraft classes before they load.
2. Rust calls Bridge.init once, passing the address of a repr(C) function table.
3. Java builds FFM downcall handles from that table and hands back upcall stubs.
4. Every worker and the Server thread attach once as daemon threads and are never detached.

## Calls by direction

| Direction | Mechanism | Used for |
|---|---|---|
| Java → Rust, leaf | FFM downcall with critical false | Getters and setters that cannot fire events |
| Java → Rust, bulk | FFM downcall with critical true | Bulk copies that pass heap arrays without copying |
| Java → Rust, may fire events | Normal FFM downcall | Anything that can re-enter Java |
| Rust → Java | FFM upcall stubs: dispatch, batchMove, runTasks | Event dispatch, batched moves, task runs |
| Rust → Java, worldgen | FFM upcall stub called from worldgen workers | Plugin chunk generators, biome providers and populators |

- Every upcall body catches Throwable. An exception escaping an upcall kills the JVM.
- No Rust lock is held across an upcall.
- Worldgen workers attach to the JVM on first use and run plugin generators in parallel, like Paper. The old generateChunkData API is synchronized unless the plugin says it is parallel capable. Java copies chunk data in and out, so plugin code never keeps a Rust pointer.
- Block populators run on every noise world, not only plugin generator worlds. A LimitedRegion also shows the block entities and entities generation placed so far, such as structure chests. What a populator adds or changes joins them, is saved with a chunk still in generation, and reaches the game once the chunk is final. ChunkLoadEvent and ChunkPopulateEvent fire for every world.
- Entities in a LimitedRegion are saved data. Common methods read and write it on the worker. Every other method runs on the Server thread on a hidden entity made from the data, and what it changed goes back into the data. No world ever gets the hidden entity, so no spawn event fires for it.
- Biomes are per block, like Paper. ChunkData, the legacy BiomeGrid, LimitedRegion, WorldGeneration and chunk snapshots read and write the block biomes of the chunk, which travel as runs of one biome. A plugin BiomeProvider is asked once per four block cell, like the vanilla biome source, and a block biome write wins over it.
- Menus built with MenuType builders, and menus opened in the world, show as the typed view of their menu type, such as AnvilView or MerchantView. Their typed getters read the open Rust menu and their setters write it, so the values stay right while the menu is open.

## Handles and identity

```java
final class CraftEntity {
    final long h;
}
```

- The handle packs the slot generation in the high 32 bits and the slot index in the low 32 bits.
- A per-slot wrapper array keeps Java object identity stable. Plugins rely on == and use entities as map keys.
- P5 sends the list of removed slots so Java clears those wrappers.
- A stale handle fails the generation check and then behaves like a dead CraftBukkit entity.
- The Rust side of the same handle is EntityId, packed with to_bits.

## EntityPub mapping

The EntityPub slab has a fixed address. Java maps it once as a MemorySegment. getLocation and getHealth are sequence-lock reads through VarHandles, with no native call.

Rust writer, owner only. An odd sequence means a write is in progress.

```rust,ignore
pub_.seq.store(seq + 1, Relaxed);
fence(Release);
pub_.x.store(x, Relaxed);
pub_.y.store(y, Relaxed);
pub_.z.store(z, Relaxed);
pub_.seq.store(seq + 2, Release);
```

Java reader, any thread. It retries until it sees the same even sequence before and after.

```java
long s0, s1;
double x, y, z;
do {
    s0 = (long) SEQ.getAcquire(slab, base);
    x = (double) X.get(slab, base + X_OFF);
    y = (double) Y.get(slab, base + Y_OFF);
    z = (double) Z.get(slab, base + Z_OFF);
    VarHandle.acquireFence();
    s1 = (long) SEQ.get(slab, base);
} while ((s0 & 1) != 0 || s0 != s1);
```

Hot fields in the slab: position, rotation, velocity, health, flags, world.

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
- Runtime libraries: Adventure, Gson, Guava, SnakeYAML, bungeecord-chat, Brigadier, SLF4J, Log4j API, Netty.
- Both plugin.yml and paper-plugin.yml are supported, including bootstrappers, loaders and lifecycle commands.
- Plugin jars are rewritten at load time with the ClassFile API to:
  - remap legacy Material names
  - redirect reflective class names
  - insert LegacyGate call sites for parallel-safe plugins
  - optionally assert that legacy code runs on the Server thread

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

### Generated API bases

- magnetite-apigen reflects over paper-api at build time. The list of interfaces lives in magnetite-bridge/build.gradle.kts.
- Each base implements every method that is still abstract after default methods, and throws UnsupportedOperationException naming the type and method.
- Hand written classes extend a base and override only what Magnetite supports. A new interface method shows up as a throwing stub, never as a compile error.
- Output goes to build/generated/sources/apibase and is compiled into magnetite-bridge.

### Init order

1. Validate the ABI argument, the header version and the header size. Versions 1 and 2 are accepted.
2. Bind every downcall the table version has. Leaf slots use the critical option, so those Rust functions must not block or call into Java.
3. Map the event flag bytes. A null pointer or fewer kinds than the table version needs fails init.
4. Rename the thread to Server thread, install logging, start the server, load and enable plugins.
5. Write the upcall stubs last. Rust reads the upcall slots only after init returns.

### Event flags

| Kind | Bit 1 | Bit 2 | Bit 4 |
|---|---|---|---|
| Join, Quit | Always, the bridge tracks players through these upcalls | Any listener from a plugin without folia-supported | Any listener below MONITOR |
| Move, Chat | Any listener | Same | Same |
| Command | Any PlayerCommandPreprocessEvent listener or any plugin command | Same, plugin commands count as listeners | Same, a plugin command always sets it |
| PreLogin, Login | Any listener | Same | Same |
| TabComplete | Any AsyncTabCompleteEvent or TabCompleteEvent listener, or a plugin command with a completer | Same | Same |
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
| magnetite.max-players | 20 | Value of getMaxPlayers |
| magnetite.ffm.critical | true | Tests set false, since their fake natives re-enter Java |
