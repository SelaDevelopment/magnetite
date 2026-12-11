package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import org.jspecify.annotations.Nullable;

/** Java view of the native table. */
public final class NativeTable {

    /** Newest table ABI version this bridge implements. */
    public static final int ABI_VERSION = 5;

    /** Oldest table ABI version this bridge still accepts. */
    public static final int MIN_ABI_VERSION = 1;

    /** Version 5 table size in bytes, header included. */
    public static final int TABLE_SIZE = 464;

    /** Version 4 table size in bytes, header included. */
    public static final int V4_TABLE_SIZE = 432;

    /** Version 3 table size in bytes, header included. */
    public static final int V3_TABLE_SIZE = 424;

    /** Event flag bytes a version 5 table carries at least, one past the last game event id. */
    public static final int V5_KINDS = 141;

    /** Event flag bytes a version 4 table carries. */
    public static final int V4_KINDS = 64;

    /** Version 2 table size in bytes, header included. */
    public static final int V2_TABLE_SIZE = 408;

    /** Event flag bytes a version 3 table carries. */
    public static final int V3_KINDS = 48;

    /** Version 1 table size in bytes, header included. */
    public static final int V1_TABLE_SIZE = 176;

    /** Header size in bytes, holding the version and the size. */
    public static final long HEADER_SIZE = 8;

    /** Doubles per entry in the move batch, from position and rotation then to. */
    public static final int MOVE_STRIDE = 10;

    /** System property that turns off the critical linker option. */
    public static final String CRITICAL_PROPERTY = "magnetite.ffm.critical";

    private static volatile @Nullable NativeTable current;

    /** What a slot holds. */
    public enum Kind {
        /** A Rust function that Java calls. */
        DOWNCALL,
        /** A Java function that Rust calls. Java writes the stub address. */
        UPCALL,
        /** A plain value or pointer. */
        DATA
    }

    /** Every slot of the table, in slot order. */
    public enum Slot {
        /** Logs one line at a level from 0 trace to 4 error. */
        LOG(Kind.DOWNCALL, FunctionDescriptor.ofVoid(JAVA_INT, ADDRESS, JAVA_INT), false, null),
        /** Current server tick. */
        CURRENT_TICK(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_LONG), true, null),
        /** Writes online entity ids and returns the total count. */
        ONLINE_PLAYERS(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT), true, null),
        /** Writes the UTF-8 name and returns its length. */
        PLAYER_NAME(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), true, null),
        /** Writes the most then least significant UUID bits. */
        PLAYER_UUID(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS), true, null),
        /** Writes position and rotation, pending teleports included. */
        PLAYER_LOCATION(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS), true, null),
        /** Sends a JSON component to one player. */
        PLAYER_SEND_MESSAGE(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, null),
        /** Kicks one player with a JSON component. */
        PLAYER_KICK(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, null),
        /** Queues a teleport for the next commit phase. */
        PLAYER_TELEPORT(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS), false, null),
        /** Sends a JSON component to every player. */
        BROADCAST(Kind.DOWNCALL, FunctionDescriptor.ofVoid(ADDRESS, JAVA_INT), false, null),
        /** Writes the tile x and z of a player. */
        PLAYER_TILE(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS), true, null),
        /** Runs sync tasks for one tick. */
        UP_RUN_TASKS(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_LONG), false, "runTasks"),
        /** A player spawned. */
        UP_PLAYER_JOIN(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_INT), false, "playerJoin"),
        /** A player left. */
        UP_PLAYER_QUIT(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_INT), false, "playerQuit"),
        /** A batch of moves with one cancel byte each. */
        UP_PLAYER_MOVES(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_INT, ADDRESS, ADDRESS, ADDRESS), false, "playerMoves"),
        /** A chat line, returns 1 when Java handled or cancelled it. */
        UP_PLAYER_CHAT(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, "playerChat"),
        /** A command line, returns 1 when Java handled or cancelled it. */
        UP_PLAYER_COMMAND(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, "playerCommand"),
        /** Disables plugins. */
        UP_SHUTDOWN(Kind.UPCALL, FunctionDescriptor.ofVoid(), false, "shutdown"),
        /** Pointer to the Rust owned event flag bytes. */
        EVENT_FLAGS(Kind.DATA, null, false, null),
        /** Number of event flag bytes. */
        EVENT_KINDS(Kind.DATA, null, false, null),
        /** Empty upcall for benchmarks. */
        UP_NOOP(Kind.UPCALL, FunctionDescriptor.ofVoid(), false, "noop"),
        /** Plugin command labels a player may see, joined by newlines. */
        UP_COMMANDS(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, "commands", 2),
        /** Completions for the last argument of a command line. */
        UP_TAB_COMPLETE(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT),
                false, "tabComplete", 2),
        /** A console line, returns 1 when Java handled or cancelled it. */
        UP_CONSOLE_COMMAND(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT), false, "consoleCommand", 2),
        /** Operator level of a player. */
        PLAYER_OP_LEVEL(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT), true, null, 2),
        /** Grants or revokes operator status. */
        PLAYER_SET_OP_LEVEL(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT), false, null, 2),
        /** Async pre login on a Rust login thread. */
        UP_PLAYER_PRE_LOGIN(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT,
                ADDRESS, JAVA_INT), false, "playerPreLogin", 2),
        /** Login before the player spawns. */
        UP_PLAYER_LOGIN(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, "playerLogin", 2),
        /** Fills the sixteen long player state record. */
        PLAYER_STATE(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS), true, null, 2),
        /** Writes one player state field. */
        PLAYER_SET_STATE(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, JAVA_LONG), false, null, 2),
        /** Remote address bytes and port. */
        PLAYER_ADDRESS(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), true, null, 2),
        /** Locale, client brand or virtual host. */
        PLAYER_CLIENT_INFO(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), true,
                null, 2),
        /** Titles, action bars, tab list text and boss bars. */
        PLAYER_SEND_UI(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false,
                null, 2),
        /** Sends a custom payload. */
        PLAYER_PLUGIN_MESSAGE(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS,
                JAVA_INT), false, null, 2),
        /** An incoming custom payload. */
        UP_PLUGIN_MESSAGE(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT), false,
                "pluginMessage", 2),
        /** Applies scoreboard operation records to what one player sees. */
        PLAYER_SCOREBOARD_OPS(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, null, 2),
        /** Every slot of a container as item codec bytes. */
        PLAYER_INVENTORY_READ(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), true,
                null, 2),
        /** Sets one container slot. */
        PLAYER_INVENTORY_WRITE(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS,
                JAVA_INT), false, null, 2),
        /** Block states of xyz positions. */
        WORLD_BLOCK_STATES(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS), true,
                null, 2),
        /** Queues block writes. */
        WORLD_SET_BLOCKS(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT, JAVA_INT), false,
                null, 2),
        /** Fills the sixteen long world info record. */
        WORLD_INFO(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS), true, null, 2),
        /** Writes one world info field. */
        WORLD_SET_INFO(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, JAVA_LONG), false, null, 2),
        /** Loaded chunk keys. */
        WORLD_LOADED_CHUNKS(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), true, null, 2),
        /** One registry in network id order. */
        REGISTRY_SNAPSHOT(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT), true,
                null, 2),
        /** Every tag of a registry. */
        TAG_SNAPSHOT(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT), true, null, 2),
        /** Reserves an entity id. */
        NEXT_ENTITY_ID(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT), true, null, 2),
        /** Last tick durations, newest first. */
        TICK_TIMES(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT), true, null, 2),
        /** Starts an orderly stop. */
        REQUEST_SHUTDOWN(Kind.DOWNCALL, FunctionDescriptor.ofVoid(ADDRESS, JAVA_INT), false, null, 2),
        /** Snapshot of one account list. */
        ACCOUNT_LISTS(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), true, null, 2),
        /** Adds or removes one account list record. */
        ACCOUNT_LIST_EDIT(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false,
                null, 2),
        /** A game event with a binary payload, returns the result length, truncated to the buffer. */
        UP_EVENT(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT), false,
                "event", 3),
        /** Opens a plugin menu, closes the open one or sets one slot of it. */
        PLAYER_MENU(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT), false, null,
                3),
        /** The multiplexed version 4 call, see HostCall. */
        HOST_CALL(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_INT, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS,
                JAVA_INT), false, null, 4),
        /** Offers a new connection to channel initialize listeners, returns 1 when a verdict follows. */
        UP_CHANNEL_OPEN(Kind.UPCALL, FunctionDescriptor.of(JAVA_INT, JAVA_LONG, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT),
                false, "channelOpen", 5),
        /** Packed frames of a hooked connection, from or for the client. */
        UP_CHANNEL_FRAMES(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_LONG, JAVA_INT, ADDRESS, JAVA_INT), false,
                "channelFrames", 5),
        /** Close, compression or encryption of a hooked connection. */
        UP_CHANNEL_EVENT(Kind.UPCALL, FunctionDescriptor.ofVoid(JAVA_LONG, JAVA_INT, JAVA_LONG), false, "channelEvent",
                5),
        /** Frames and signals leaving a Java pipeline toward Rust. */
        CHANNEL_EMIT(Kind.DOWNCALL, FunctionDescriptor.of(JAVA_INT, JAVA_LONG, JAVA_INT, JAVA_LONG, ADDRESS, JAVA_INT),
                false, null, 5);

        private final Kind kind;
        private final @Nullable FunctionDescriptor descriptor;
        private final boolean leaf;
        private final @Nullable String target;
        private final int since;

        Slot(Kind kind, @Nullable FunctionDescriptor descriptor, boolean leaf, @Nullable String target) {
            this(kind, descriptor, leaf, target, 1);
        }

        Slot(Kind kind, @Nullable FunctionDescriptor descriptor, boolean leaf, @Nullable String target, int since) {
            this.kind = kind;
            this.descriptor = descriptor;
            this.leaf = leaf;
            this.target = target;
            this.since = since;
        }

        /** Returns the slot index. */
        public int index() {
            return ordinal();
        }

        /** Returns the byte offset of the slot in the table. */
        public long offset() {
            return HEADER_SIZE + 8L * ordinal();
        }

        /** Returns what the slot holds. */
        public Kind kind() {
            return kind;
        }

        /** Returns the first table version that has this slot. */
        public int since() {
            return since;
        }

        /** Returns the C signature of a function slot. */
        public FunctionDescriptor descriptor() {
            FunctionDescriptor d = descriptor;
            if (d == null) {
                throw new IllegalStateException(this + " is a data slot");
            }
            return d;
        }

        /** Tells whether the downcall is a leaf getter bound with the critical option. */
        public boolean leaf() {
            return leaf;
        }
    }

    private final MemorySegment table;
    private final int version;
    private final @Nullable MethodHandle[] downcalls;
    private final EventFlags eventFlags;

    private NativeTable(MemorySegment table, int version, @Nullable MethodHandle[] downcalls, EventFlags eventFlags) {
        this.table = table;
        this.version = version;
        this.downcalls = downcalls;
        this.eventFlags = eventFlags;
    }

    /** Returns the table size of a version. */
    public static int tableSize(int version) {
        return version >= 5 ? TABLE_SIZE : version >= 4 ? V4_TABLE_SIZE : version >= 3 ? V3_TABLE_SIZE
                : version >= 2 ? V2_TABLE_SIZE : V1_TABLE_SIZE;
    }

    /** Returns the number of event kinds a version must provide. */
    public static int requiredKinds(int version) {
        return version >= 5 ? V5_KINDS : version >= 4 ? V4_KINDS : version >= 3 ? V3_KINDS : version >= 2 ? EventKind.values().length : EventKind.V1_KINDS;
    }

    /** Validates the table at an address, binds every downcall and maps the event flags. */
    @SuppressWarnings("restricted")
    static NativeTable bind(long address) {
        if (ADDRESS.byteSize() != 8) {
            throw new IllegalStateException("Magnetite needs a 64 bit JVM");
        }
        MemorySegment header = MemorySegment.ofAddress(address).reinterpret(HEADER_SIZE);
        int abi = header.get(JAVA_INT, 0);
        int size = header.get(JAVA_INT, 4);
        if (abi < MIN_ABI_VERSION || abi > ABI_VERSION) {
            throw new IllegalStateException("Table header ABI is " + abi + ", bridge supports " + MIN_ABI_VERSION
                    + " to " + ABI_VERSION);
        }
        if (size != tableSize(abi)) {
            throw new IllegalStateException("Table size is " + size + ", bridge expects " + tableSize(abi));
        }
        MemorySegment table = MemorySegment.ofAddress(address).reinterpret(size);
        boolean critical = Boolean.parseBoolean(System.getProperty(CRITICAL_PROPERTY, "true"));
        Linker linker = Linker.nativeLinker();
        Slot[] slots = Slot.values();
        @Nullable MethodHandle[] handles = new MethodHandle[slots.length];
        for (Slot slot : slots) {
            if (slot.kind() != Kind.DOWNCALL || slot.since() > abi) {
                continue;
            }
            long fn = table.get(JAVA_LONG, slot.offset());
            if (fn == 0) {
                throw new IllegalStateException("Downcall slot " + slot + " is null");
            }
            MemorySegment target = MemorySegment.ofAddress(fn);
            handles[slot.index()] = critical && slot.leaf()
                    ? linker.downcallHandle(target, slot.descriptor(), Linker.Option.critical(false))
                    : linker.downcallHandle(target, slot.descriptor());
        }
        long flagsAddress = table.get(JAVA_LONG, Slot.EVENT_FLAGS.offset());
        long kinds = table.get(JAVA_LONG, Slot.EVENT_KINDS.offset());
        if (flagsAddress == 0) {
            throw new IllegalStateException("Event flag pointer is null");
        }
        if (kinds < requiredKinds(abi)) {
            throw new IllegalStateException("Table has " + kinds + " event kinds, bridge needs " + requiredKinds(abi));
        }
        EventFlags flags = new EventFlags(MemorySegment.ofAddress(flagsAddress).reinterpret(kinds));
        return new NativeTable(table, abi, handles, flags);
    }

    /** Publishes the bound table so downcall users can initialize. */
    static void install(NativeTable bound) {
        current = bound;
    }

    /** Returns the installed table. */
    public static NativeTable current() {
        NativeTable t = current;
        if (t == null) {
            throw new IllegalStateException("Native table is not bound yet");
        }
        return t;
    }

    /** Returns the ABI version of the bound table. */
    public int version() {
        return version;
    }

    /** Tells whether the bound table has a slot. */
    public boolean has(Slot slot) {
        return slot.since() <= version;
    }

    /** Returns the handle bound for a downcall slot. */
    public MethodHandle downcall(Slot slot) {
        MethodHandle h = downcalls[slot.index()];
        if (h == null) {
            throw new IllegalArgumentException(slot + " is not a bound downcall");
        }
        return h;
    }

    /** Returns the handle of a downcall slot, or null when this table version lacks it. */
    public @Nullable MethodHandle downcallOrNull(Slot slot) {
        return downcalls[slot.index()];
    }

    /** Returns the event flags shared with Rust. */
    public EventFlags eventFlags() {
        return eventFlags;
    }

    /** Creates the upcall stubs in the global arena and writes their addresses into the table. */
    @SuppressWarnings("restricted")
    void installUpcalls() {
        Linker linker = Linker.nativeLinker();
        MethodHandles.Lookup lookup = MethodHandles.lookup();
        for (Slot slot : Slot.values()) {
            if (slot.kind() != Kind.UPCALL || slot.since() > version) {
                continue;
            }
            String name = slot.target;
            if (name == null) {
                throw new IllegalStateException(slot + " has no target");
            }
            MethodHandle target;
            try {
                target = lookup.findStatic(Upcalls.class, name, slot.descriptor().toMethodType());
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException("Upcall target " + name + " is missing", e);
            }
            MemorySegment stub = linker.upcallStub(target, slot.descriptor(), Arena.global());
            table.set(JAVA_LONG, slot.offset(), stub.address());
        }
    }
}
