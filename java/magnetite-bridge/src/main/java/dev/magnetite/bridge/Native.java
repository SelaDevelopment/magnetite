package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_DOUBLE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import dev.magnetite.bridge.NativeTable.Slot;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SegmentAllocator;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;
import java.util.UUID;
import org.jspecify.annotations.Nullable;

/** Typed wrappers over the downcall slots. */
public final class Native {

    /** Return code of a call whose player is gone. */
    public static final int GONE = -1;

    private static final NativeTable TABLE = NativeTable.current();
    private static final MethodHandle LOG = TABLE.downcall(Slot.LOG);
    private static final MethodHandle CURRENT_TICK = TABLE.downcall(Slot.CURRENT_TICK);
    private static final MethodHandle ONLINE_PLAYERS = TABLE.downcall(Slot.ONLINE_PLAYERS);
    private static final MethodHandle PLAYER_NAME = TABLE.downcall(Slot.PLAYER_NAME);
    private static final MethodHandle PLAYER_UUID = TABLE.downcall(Slot.PLAYER_UUID);
    private static final MethodHandle PLAYER_LOCATION = TABLE.downcall(Slot.PLAYER_LOCATION);
    private static final MethodHandle PLAYER_SEND_MESSAGE = TABLE.downcall(Slot.PLAYER_SEND_MESSAGE);
    private static final MethodHandle PLAYER_KICK = TABLE.downcall(Slot.PLAYER_KICK);
    private static final MethodHandle PLAYER_TELEPORT = TABLE.downcall(Slot.PLAYER_TELEPORT);
    private static final MethodHandle BROADCAST = TABLE.downcall(Slot.BROADCAST);
    private static final MethodHandle PLAYER_TILE = TABLE.downcall(Slot.PLAYER_TILE);

    // Version 2 slots, null on a version 1 table.
    private static final boolean ABI2 = TABLE.version() >= 2;
    private static final @Nullable MethodHandle PLAYER_OP_LEVEL = TABLE.downcallOrNull(Slot.PLAYER_OP_LEVEL);
    private static final @Nullable MethodHandle PLAYER_SET_OP_LEVEL = TABLE.downcallOrNull(Slot.PLAYER_SET_OP_LEVEL);
    private static final @Nullable MethodHandle PLAYER_STATE = TABLE.downcallOrNull(Slot.PLAYER_STATE);
    private static final @Nullable MethodHandle PLAYER_SET_STATE = TABLE.downcallOrNull(Slot.PLAYER_SET_STATE);
    private static final @Nullable MethodHandle PLAYER_ADDRESS = TABLE.downcallOrNull(Slot.PLAYER_ADDRESS);
    private static final @Nullable MethodHandle PLAYER_CLIENT_INFO = TABLE.downcallOrNull(Slot.PLAYER_CLIENT_INFO);
    private static final @Nullable MethodHandle PLAYER_SEND_UI = TABLE.downcallOrNull(Slot.PLAYER_SEND_UI);
    private static final @Nullable MethodHandle PLAYER_PLUGIN_MESSAGE = TABLE.downcallOrNull(Slot.PLAYER_PLUGIN_MESSAGE);
    private static final @Nullable MethodHandle PLAYER_SCOREBOARD_OPS = TABLE.downcallOrNull(Slot.PLAYER_SCOREBOARD_OPS);
    private static final @Nullable MethodHandle PLAYER_INVENTORY_READ = TABLE.downcallOrNull(Slot.PLAYER_INVENTORY_READ);
    private static final @Nullable MethodHandle PLAYER_INVENTORY_WRITE = TABLE.downcallOrNull(Slot.PLAYER_INVENTORY_WRITE);
    private static final @Nullable MethodHandle WORLD_BLOCK_STATES = TABLE.downcallOrNull(Slot.WORLD_BLOCK_STATES);
    private static final @Nullable MethodHandle WORLD_SET_BLOCKS = TABLE.downcallOrNull(Slot.WORLD_SET_BLOCKS);
    private static final @Nullable MethodHandle WORLD_INFO = TABLE.downcallOrNull(Slot.WORLD_INFO);
    private static final @Nullable MethodHandle WORLD_SET_INFO = TABLE.downcallOrNull(Slot.WORLD_SET_INFO);
    private static final @Nullable MethodHandle WORLD_LOADED_CHUNKS = TABLE.downcallOrNull(Slot.WORLD_LOADED_CHUNKS);
    private static final @Nullable MethodHandle REGISTRY_SNAPSHOT = TABLE.downcallOrNull(Slot.REGISTRY_SNAPSHOT);
    private static final @Nullable MethodHandle TAG_SNAPSHOT = TABLE.downcallOrNull(Slot.TAG_SNAPSHOT);
    private static final @Nullable MethodHandle NEXT_ENTITY_ID = TABLE.downcallOrNull(Slot.NEXT_ENTITY_ID);
    private static final @Nullable MethodHandle TICK_TIMES = TABLE.downcallOrNull(Slot.TICK_TIMES);
    private static final @Nullable MethodHandle REQUEST_SHUTDOWN = TABLE.downcallOrNull(Slot.REQUEST_SHUTDOWN);
    private static final @Nullable MethodHandle ACCOUNT_LISTS = TABLE.downcallOrNull(Slot.ACCOUNT_LISTS);
    private static final @Nullable MethodHandle ACCOUNT_LIST_EDIT = TABLE.downcallOrNull(Slot.ACCOUNT_LIST_EDIT);

    private static final int NAME_CAPACITY = 64;
    private static final int PLAYER_CAPACITY = 256;
    private static final int BUFFER_CAPACITY = 4096;

    private Native() {
    }

    /** Logs one line through Rust. */
    public static void log(int level, String message) {
        byte[] bytes = message.getBytes(StandardCharsets.UTF_8);
        try (Scratch arena = Scratch.open()) {
            MemorySegment text = arena.allocateFrom(JAVA_BYTE, bytes);
            LOG.invokeExact(level, text, bytes.length);
        } catch (Throwable t) {
            throw failure(Slot.LOG, t);
        }
    }

    /** Returns the current server tick from the host. */
    public static long currentTick() {
        try {
            return (long) CURRENT_TICK.invokeExact();
        } catch (Throwable t) {
            throw failure(Slot.CURRENT_TICK, t);
        }
    }

    /** Returns the entity ids of every online player. */
    public static int[] onlinePlayers() {
        int capacity = PLAYER_CAPACITY;
        while (true) {
            try (Scratch arena = Scratch.open()) {
                MemorySegment out = arena.allocate(JAVA_INT, capacity);
                int total = (int) ONLINE_PLAYERS.invokeExact(out, capacity);
                if (total <= capacity) {
                    return out.asSlice(0, 4L * Math.max(total, 0)).toArray(JAVA_INT);
                }
                capacity = total;
            } catch (Throwable t) {
                throw failure(Slot.ONLINE_PLAYERS, t);
            }
        }
    }

    /** Returns the name of a player by host id, null when the player is gone. */
    public static @Nullable String playerName(int id) {
        int capacity = NAME_CAPACITY;
        while (true) {
            try (Scratch arena = Scratch.open()) {
                MemorySegment out = arena.allocate(capacity);
                int length = (int) PLAYER_NAME.invokeExact(id, out, capacity);
                if (length < 0) {
                    return null;
                }
                if (length <= capacity) {
                    return new String(out.asSlice(0, length).toArray(JAVA_BYTE), StandardCharsets.UTF_8);
                }
                capacity = length;
            } catch (Throwable t) {
                throw failure(Slot.PLAYER_NAME, t);
            }
        }
    }

    /** Returns the UUID of a player by host id, null when the player is gone. */
    public static @Nullable UUID playerUuid(int id) {
        try (Scratch arena = Scratch.open()) {
            MemorySegment out = arena.allocate(JAVA_LONG, 2);
            int code = (int) PLAYER_UUID.invokeExact(id, out);
            if (code < 0) {
                return null;
            }
            return new UUID(out.getAtIndex(JAVA_LONG, 0), out.getAtIndex(JAVA_LONG, 1));
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_UUID, t);
        }
    }

    /** Reads position and rotation, pending teleports included. */
    public static boolean playerLocation(int id, double[] out) {
        try (Scratch arena = Scratch.open()) {
            MemorySegment buffer = arena.allocate(JAVA_DOUBLE, 5);
            int code = (int) PLAYER_LOCATION.invokeExact(id, buffer);
            if (code < 0) {
                return false;
            }
            MemorySegment.copy(buffer, JAVA_DOUBLE, 0, out, 0, 5);
            return true;
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_LOCATION, t);
        }
    }

    /** Sends a component to one player. */
    public static int sendMessage(int id, String json) {
        byte[] bytes = json.getBytes(StandardCharsets.UTF_8);
        try (Scratch arena = Scratch.open()) {
            MemorySegment text = arena.allocateFrom(JAVA_BYTE, bytes);
            return (int) PLAYER_SEND_MESSAGE.invokeExact(id, text, bytes.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_SEND_MESSAGE, t);
        }
    }

    /** Kicks one player. */
    public static int kick(int id, String json) {
        byte[] bytes = json.getBytes(StandardCharsets.UTF_8);
        try (Scratch arena = Scratch.open()) {
            MemorySegment text = arena.allocateFrom(JAVA_BYTE, bytes);
            return (int) PLAYER_KICK.invokeExact(id, text, bytes.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_KICK, t);
        }
    }

    /** Queues a teleport for the next commit phase. Later location reads already see it. */
    public static boolean teleport(int id, double x, double y, double z, float yaw, float pitch) {
        try (Scratch arena = Scratch.open()) {
            MemorySegment pos = arena.allocateFrom(JAVA_DOUBLE, x, y, z, yaw, pitch);
            int code = (int) PLAYER_TELEPORT.invokeExact(id, pos);
            return code >= 0;
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_TELEPORT, t);
        }
    }

    /** Sends a component to every player. */
    public static void broadcast(String json) {
        byte[] bytes = json.getBytes(StandardCharsets.UTF_8);
        try (Scratch arena = Scratch.open()) {
            MemorySegment text = arena.allocateFrom(JAVA_BYTE, bytes);
            BROADCAST.invokeExact(text, bytes.length);
        } catch (Throwable t) {
            throw failure(Slot.BROADCAST, t);
        }
    }

    /** Returns the tile x and z of a player, null when the player is gone. */
    public static int @Nullable [] playerTile(int id) {
        try (Scratch arena = Scratch.open()) {
            MemorySegment out = arena.allocate(JAVA_INT, 2);
            int code = (int) PLAYER_TILE.invokeExact(id, out);
            if (code < 0) {
                return null;
            }
            return out.toArray(JAVA_INT);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_TILE, t);
        }
    }

    // Version 2

    /** Tells whether the bound table has the version 2 slots. */
    public static boolean abi2() {
        return ABI2;
    }

    /** Returns the operator level of a player. */
    public static int opLevel(int id) {
        MethodHandle h = PLAYER_OP_LEVEL;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try {
            return (int) h.invokeExact(id);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_OP_LEVEL, t);
        }
    }

    /** Grants or revokes operator status. Rust persists ops.json and resends permissions. */
    public static int setOpLevel(int id, int level) {
        MethodHandle h = PLAYER_SET_OP_LEVEL;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try {
            return (int) h.invokeExact(id, level);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_SET_OP_LEVEL, t);
        }
    }

    /** Reads the player state record. */
    public static long @Nullable [] playerState(int id) {
        MethodHandle h = PLAYER_STATE;
        if (h == null) {
            return null;
        }
        try (Scratch arena = Scratch.open()) {
            MemorySegment out = arena.allocate(JAVA_LONG, Abi.STATE_LEN);
            int code = (int) h.invokeExact(id, out);
            return code < 0 ? null : out.toArray(JAVA_LONG);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_STATE, t);
        }
    }

    /** Writes one player state field, applied in the next commit phase. */
    public static int setPlayerState(int id, int field, long value) {
        MethodHandle h = PLAYER_SET_STATE;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try {
            return (int) h.invokeExact(id, field, value);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_SET_STATE, t);
        }
    }

    /** Returns the remote address bytes followed by the port as two big endian bytes. */
    public static byte @Nullable [] playerAddress(int id) {
        MethodHandle h = PLAYER_ADDRESS;
        if (h == null) {
            return null;
        }
        return buffered(Slot.PLAYER_ADDRESS, (out, cap) -> (int) h.invokeExact(id, out, cap));
    }

    /** Returns a client string. */
    public static @Nullable String clientInfo(int id, int kind) {
        MethodHandle h = PLAYER_CLIENT_INFO;
        if (h == null) {
            return null;
        }
        byte[] bytes = buffered(Slot.PLAYER_CLIENT_INFO, (out, cap) -> (int) h.invokeExact(id, kind, out, cap));
        return bytes == null ? null : new String(bytes, StandardCharsets.UTF_8);
    }

    /** Shows a title, action bar, tab list text or boss bar. */
    public static int sendUi(int id, int kind, byte[] data) {
        MethodHandle h = PLAYER_SEND_UI;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try (Scratch arena = Scratch.open()) {
            MemorySegment seg = segment(arena, data);
            return (int) h.invokeExact(id, kind, seg, data.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_SEND_UI, t);
        }
    }

    /** Sends a JSON text UI kind. */
    public static int sendUi(int id, int kind, String json) {
        return sendUi(id, kind, json.getBytes(StandardCharsets.UTF_8));
    }

    /** Sends a custom payload to a player. */
    public static int pluginMessage(int id, String channel, byte[] data) {
        MethodHandle h = PLAYER_PLUGIN_MESSAGE;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        byte[] name = channel.getBytes(StandardCharsets.UTF_8);
        try (Scratch arena = Scratch.open()) {
            return (int) h.invokeExact(id, segment(arena, name), name.length, segment(arena, data), data.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_PLUGIN_MESSAGE, t);
        }
    }

    /** Applies scoreboard operation records to what one player sees. */
    public static int scoreboardOps(int id, byte[] ops) {
        MethodHandle h = PLAYER_SCOREBOARD_OPS;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try (Scratch arena = Scratch.open()) {
            return (int) h.invokeExact(id, segment(arena, ops), ops.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_SCOREBOARD_OPS, t);
        }
    }

    /** Reads every slot of a container. */
    public static byte @Nullable [] inventoryRead(int id, int container) {
        MethodHandle h = PLAYER_INVENTORY_READ;
        if (h == null) {
            return null;
        }
        return buffered(Slot.PLAYER_INVENTORY_READ, (out, cap) -> (int) h.invokeExact(id, container, out, cap));
    }

    /** Sets one container slot, applied in the next commit phase. */
    public static int inventoryWrite(int id, int container, int slot, byte[] item) {
        MethodHandle h = PLAYER_INVENTORY_WRITE;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try (Scratch arena = Scratch.open()) {
            return (int) h.invokeExact(id, container, slot, segment(arena, item), item.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_INVENTORY_WRITE, t);
        }
    }

    /** Opens a plugin menu or closes the open menu, applied in the next tick. */
    public static int playerMenu(int id, int op, byte[] data) {
        // Menu ops are rare, so the handle comes from the bound table each time like the host call.
        MethodHandle h = NativeTable.current().downcallOrNull(Slot.PLAYER_MENU);
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try (Scratch arena = Scratch.open()) {
            return (int) h.invokeExact(id, op, segment(arena, data), data.length);
        } catch (Throwable t) {
            throw failure(Slot.PLAYER_MENU, t);
        }
    }

    /** Reads block states. */
    public static int blockStates(int world, int[] positions, int[] out) {
        MethodHandle h = WORLD_BLOCK_STATES;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        int count = positions.length / 3;
        try (Scratch arena = Scratch.open()) {
            MemorySegment pos = arena.allocateFrom(JAVA_INT, positions);
            MemorySegment states = arena.allocate(JAVA_INT, Math.max(count, 1));
            int code = (int) h.invokeExact(world, pos, count, states);
            if (code == 0) {
                MemorySegment.copy(states, JAVA_INT, 0, out, 0, Math.min(count, out.length));
            }
            return code;
        } catch (Throwable t) {
            throw failure(Slot.WORLD_BLOCK_STATES, t);
        }
    }

    /** Queues block writes, applied in the next commit phase. Reads see them at once. */
    public static int setBlocks(int world, int[] records, int flags) {
        MethodHandle h = WORLD_SET_BLOCKS;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try (Scratch arena = Scratch.open()) {
            return (int) h.invokeExact(world, arena.allocateFrom(JAVA_INT, records), records.length / 4, flags);
        } catch (Throwable t) {
            throw failure(Slot.WORLD_SET_BLOCKS, t);
        }
    }

    /** Reads the world info record. */
    public static long @Nullable [] worldInfo(int world) {
        MethodHandle h = WORLD_INFO;
        if (h == null) {
            return null;
        }
        try (Scratch arena = Scratch.open()) {
            MemorySegment out = arena.allocate(JAVA_LONG, Abi.WORLD_LEN);
            int code = (int) h.invokeExact(world, out);
            return code < 0 ? null : out.toArray(JAVA_LONG);
        } catch (Throwable t) {
            throw failure(Slot.WORLD_INFO, t);
        }
    }

    /** Writes one world info field. */
    public static int setWorldInfo(int world, int field, long value) {
        MethodHandle h = WORLD_SET_INFO;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try {
            return (int) h.invokeExact(world, field, value);
        } catch (Throwable t) {
            throw failure(Slot.WORLD_SET_INFO, t);
        }
    }

    /** Returns the loaded chunk keys, x in the low half and z in the high half. */
    public static long @Nullable [] loadedChunks(int world) {
        MethodHandle h = WORLD_LOADED_CHUNKS;
        if (h == null) {
            return null;
        }
        int capacity = PLAYER_CAPACITY * 16;
        while (true) {
            try (Scratch arena = Scratch.open()) {
                MemorySegment out = arena.allocate(JAVA_LONG, capacity);
                int total = (int) h.invokeExact(world, out, capacity);
                if (total < 0) {
                    return null;
                }
                if (total <= capacity) {
                    return out.asSlice(0, 8L * total).toArray(JAVA_LONG);
                }
                capacity = total;
            } catch (Throwable t) {
                throw failure(Slot.WORLD_LOADED_CHUNKS, t);
            }
        }
    }

    /** Returns one registry in network id order, each entry as its key and a fact list. */
    public static byte @Nullable [] registrySnapshot(String registry) {
        MethodHandle h = REGISTRY_SNAPSHOT;
        if (h == null) {
            return null;
        }
        byte[] name = registry.getBytes(StandardCharsets.UTF_8);
        return buffered(Slot.REGISTRY_SNAPSHOT, (out, cap) -> {
            try (Scratch arena = Scratch.open()) {
                return (int) h.invokeExact(segment(arena, name), name.length, out, cap);
            }
        });
    }

    /** Returns every tag of a registry with its member network ids. */
    public static byte @Nullable [] tagSnapshot(String registry) {
        MethodHandle h = TAG_SNAPSHOT;
        if (h == null) {
            return null;
        }
        byte[] name = registry.getBytes(StandardCharsets.UTF_8);
        return buffered(Slot.TAG_SNAPSHOT, (out, cap) -> {
            try (Scratch arena = Scratch.open()) {
                return (int) h.invokeExact(segment(arena, name), name.length, out, cap);
            }
        });
    }

    /** Reserves an entity id that no Rust entity will use. */
    public static int nextEntityId() {
        MethodHandle h = NEXT_ENTITY_ID;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try {
            return (int) h.invokeExact();
        } catch (Throwable t) {
            throw failure(Slot.NEXT_ENTITY_ID, t);
        }
    }

    /** Returns the last full tick durations, newest first. */
    public static long[] tickTimes() {
        MethodHandle h = TICK_TIMES;
        if (h == null) {
            return new long[0];
        }
        int capacity = 128;
        while (true) {
            try (Scratch arena = Scratch.open()) {
                MemorySegment out = arena.allocate(JAVA_LONG, capacity);
                int total = (int) h.invokeExact(out, capacity);
                if (total <= capacity) {
                    return out.asSlice(0, 8L * Math.max(total, 0)).toArray(JAVA_LONG);
                }
                capacity = total;
            } catch (Throwable t) {
                throw failure(Slot.TICK_TIMES, t);
            }
        }
    }

    /** Asks Rust to stop the server, kicking players with a message. */
    public static boolean requestShutdown(String json) {
        MethodHandle h = REQUEST_SHUTDOWN;
        if (h == null) {
            return false;
        }
        byte[] bytes = json.getBytes(StandardCharsets.UTF_8);
        try (Scratch arena = Scratch.open()) {
            h.invokeExact(segment(arena, bytes), bytes.length);
            return true;
        } catch (Throwable t) {
            throw failure(Slot.REQUEST_SHUTDOWN, t);
        }
    }

    /** Returns a snapshot of one account list, records of seven texts each. */
    public static byte @Nullable [] accountList(int list) {
        MethodHandle h = ACCOUNT_LISTS;
        if (h == null) {
            return null;
        }
        return buffered(Slot.ACCOUNT_LISTS, (out, cap) -> (int) h.invokeExact(list, out, cap));
    }

    /** Adds or removes one account list record. Rust persists the json file. */
    public static int accountListEdit(int list, int op, byte[] record) {
        MethodHandle h = ACCOUNT_LIST_EDIT;
        if (h == null) {
            return Abi.UNSUPPORTED;
        }
        try (Scratch arena = Scratch.open()) {
            return (int) h.invokeExact(list, op, segment(arena, record), record.length);
        } catch (Throwable t) {
            throw failure(Slot.ACCOUNT_LIST_EDIT, t);
        }
    }

    @FunctionalInterface
    private interface Fill {
        int call(MemorySegment out, int capacity) throws Throwable;
    }

    // Applies the buffer rule, retrying once with the full length.
    private static byte @Nullable [] buffered(Slot slot, Fill fill) {
        int capacity = BUFFER_CAPACITY;
        for (int attempt = 0; attempt < 3; attempt++) {
            try (Scratch arena = Scratch.open()) {
                MemorySegment out = arena.allocate(capacity);
                int length = fill.call(out, capacity);
                if (length < 0) {
                    return null;
                }
                if (length <= capacity) {
                    return out.asSlice(0, length).toArray(JAVA_BYTE);
                }
                capacity = length;
            } catch (Throwable t) {
                throw failure(slot, t);
            }
        }
        return null;
    }

    private static MemorySegment segment(SegmentAllocator arena, byte[] bytes) {
        return bytes.length == 0 ? arena.allocate(1) : arena.allocateFrom(JAVA_BYTE, bytes);
    }

    private static RuntimeException failure(Slot slot, Throwable t) {
        if (t instanceof Error e) {
            throw e;
        }
        if (t instanceof RuntimeException r) {
            return r;
        }
        return new IllegalStateException("Downcall " + slot + " failed", t);
    }
}
