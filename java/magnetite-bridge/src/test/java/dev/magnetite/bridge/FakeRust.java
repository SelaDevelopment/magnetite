package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_DOUBLE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;

import java.lang.foreign.MemorySegment;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.BiFunction;
import java.util.function.Function;
import java.util.function.UnaryOperator;
import org.jspecify.annotations.Nullable;

/** Stand in for the Rust host. */
@SuppressWarnings("restricted")
final class FakeRust {

    /** A player the fake host knows about. */
    static final class FakePlayer {
        final int id;
        final String name;
        final UUID uuid;
        final double[] location;

        FakePlayer(int id, String name, UUID uuid, double x, double y, double z) {
            this.id = id;
            this.name = name;
            this.uuid = uuid;
            this.location = new double[] {x, y, z, 0, 0};
        }

        synchronized double[] location() {
            return location.clone();
        }

        synchronized void move(double[] to) {
            System.arraycopy(to, 0, location, 0, 5);
        }
    }

    static final AtomicLong TICK = new AtomicLong(100);
    static final Map<Integer, FakePlayer> PLAYERS = new ConcurrentHashMap<>();
    // Registry entries by registry and key.
    static final Map<String, String> ENTRIES = new ConcurrentHashMap<>(Map.of(
            "worldgen/structure minecraft:igloo", "{\"type\":\"minecraft:igloo\"}",
            "point_of_interest_type minecraft:meeting", "{\"max_tickets\":32,\"states\":[1]}"));
    // Log lines without color codes.
    static final List<String> LOGS = new CopyOnWriteArrayList<>();
    // Log lines as Java sent them.
    static final List<String> RAW_LOGS = new CopyOnWriteArrayList<>();
    static final Map<Integer, List<String>> MESSAGES = new ConcurrentHashMap<>();
    static final List<String> BROADCASTS = new CopyOnWriteArrayList<>();
    static final Map<Integer, String> KICKS = new ConcurrentHashMap<>();
    static final AtomicLong TICK_CALLS = new AtomicLong();

    // Names of the threads that logged.
    static final Set<String> LOG_THREADS = ConcurrentHashMap.newKeySet();
    private static final int LOG_LINE = 173;

    private FakeRust() {
    }

    static List<String> messages(int id) {
        return MESSAGES.computeIfAbsent(id, k -> new CopyOnWriteArrayList<>());
    }

    private static String utf8(MemorySegment text, int length) {
        if (length <= 0) {
            return "";
        }
        return new String(text.reinterpret(length).toArray(JAVA_BYTE), StandardCharsets.UTF_8);
    }

    static void log(int level, MemorySegment text, int length) {
        log(level, utf8(text, length));
    }

    private static void log(int level, String line) {
        RAW_LOGS.add(level + " " + line);
        LOGS.add(level + " " + line.replaceAll("\u00a7[0-9a-fk-orxA-FK-ORX]", ""));
        System.out.println("[rust log " + level + "] " + line);
    }

    static long currentTick() {
        TICK_CALLS.incrementAndGet();
        return TICK.get();
    }

    static int onlinePlayers(MemorySegment out, int capacity) {
        Integer[] ids = PLAYERS.keySet().stream().sorted().toArray(Integer[]::new);
        MemorySegment view = out.reinterpret(4L * Math.max(capacity, 0));
        for (int i = 0; i < ids.length && i < capacity; i++) {
            view.setAtIndex(JAVA_INT, i, ids[i]);
        }
        return ids.length;
    }

    static int playerName(int id, MemorySegment out, int capacity) {
        FakePlayer player = PLAYERS.get(id);
        if (player == null) {
            return -1;
        }
        byte[] bytes = player.name.getBytes(StandardCharsets.UTF_8);
        MemorySegment view = out.reinterpret(Math.max(capacity, 0));
        MemorySegment.copy(bytes, 0, view, JAVA_BYTE, 0, Math.min(bytes.length, capacity));
        return bytes.length;
    }

    static int playerUuid(int id, MemorySegment out) {
        FakePlayer player = PLAYERS.get(id);
        if (player == null) {
            return -1;
        }
        MemorySegment view = out.reinterpret(16);
        view.setAtIndex(JAVA_LONG, 0, player.uuid.getMostSignificantBits());
        view.setAtIndex(JAVA_LONG, 1, player.uuid.getLeastSignificantBits());
        return 0;
    }

    static int playerLocation(int id, MemorySegment out) {
        FakePlayer player = PLAYERS.get(id);
        if (player == null) {
            return -1;
        }
        MemorySegment.copy(player.location(), 0, out.reinterpret(40), JAVA_DOUBLE, 0, 5);
        return 0;
    }

    static int playerSendMessage(int id, MemorySegment json, int length) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        messages(id).add(utf8(json, length));
        return 0;
    }

    static int playerKick(int id, MemorySegment json, int length) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        KICKS.put(id, utf8(json, length));
        return 0;
    }

    static int playerTeleport(int id, MemorySegment pos) {
        FakePlayer player = PLAYERS.get(id);
        if (player == null) {
            return -1;
        }
        player.move(pos.reinterpret(40).toArray(JAVA_DOUBLE));
        return 1;
    }

    static void broadcast(MemorySegment json, int length) {
        BROADCASTS.add(utf8(json, length));
    }

    // Version 2

    /** One UI downcall. */
    record Ui(int id, int kind, byte[] data) {
        String text() {
            return new String(data, StandardCharsets.UTF_8);
        }
    }

    /** One custom payload sent to a player. */
    record Payload(int id, String channel, byte[] data) {
    }

    /** One scoreboard operation batch and the player it went to. */
    record Ops(int id, byte[] data) {
    }

    static final Map<UUID, Integer> OPS = new ConcurrentHashMap<>();
    static final Map<Integer, long[]> STATES = new ConcurrentHashMap<>();
    static final AtomicLong COMMAND_REFRESHES = new AtomicLong();
    static final List<Ui> UI = new CopyOnWriteArrayList<>();
    static final List<Payload> PAYLOADS = new CopyOnWriteArrayList<>();
    // Channels clients listed before the join and those the server announced last.
    static final Map<Integer, String> LISTED = new ConcurrentHashMap<>();
    static volatile String announced = "";
    static final Map<Integer, byte[]> WORLD_VALUES = new ConcurrentHashMap<>();
    static final List<byte[]> ORDERS = new CopyOnWriteArrayList<>();
    static final List<byte[]> SCOREBOARD_OPS = new CopyOnWriteArrayList<>();
    static final List<Ops> SCOREBOARD_SENT = new CopyOnWriteArrayList<>();
    // Scoreboard work of the server by mode and what it tells plugins.
    static final List<Ops> BOARD_WORK = new CopyOnWriteArrayList<>();
    static final List<byte[]> BOARD_NEWS = new CopyOnWriteArrayList<>();
    static final Map<String, byte[][]> CONTAINERS = new ConcurrentHashMap<>();
    static final Map<Long, Integer> BLOCKS = new ConcurrentHashMap<>();
    static final long[] WORLD = new long[16];
    // The ticks, pause and rate bits of each clock.
    private static final long[][] CLOCKS = {{0, 0, Float.floatToIntBits(1)}, {0, 0, Float.floatToIntBits(1)}};
    static final AtomicInteger NEXT_ENTITY = new AtomicInteger(1_000_000);
    static final List<String> SHUTDOWNS = new CopyOnWriteArrayList<>();
    static final Map<Integer, List<String[]>> LISTS = new ConcurrentHashMap<>();
    static final AtomicLong BLOCK_READS_OFF_THREAD = new AtomicLong();

    /** Fake block state ids. */
    static final int AIR = 0;
    static final int STONE = 1;
    static final int GRASS_BLOCK = 3;
    static final int DIRT = 4;
    static final int GOLD_BLOCK = 5;

    static {
        WORLD[0] = 24_000;
        WORLD[1] = 6_000;
        WORLD[4] = 2;
        WORLD[5] = 0;
        WORLD[6] = 64;
        WORLD[7] = 0;
        WORLD[8] = 12345;
        WORLD[11] = Double.doubleToLongBits(5.9999968E7);
    }

    private static long[] state(int id) {
        return STATES.computeIfAbsent(id, k -> new long[] {
            0, -1, Double.doubleToLongBits(20), Double.doubleToLongBits(20), 20, Double.doubleToLongBits(5), 0,
            0, 0, 0, 16, Double.doubleToLongBits(0.1), Double.doubleToLongBits(0.05), 0, 0, 10,
        });
    }

    private static int fill(MemorySegment out, int capacity, byte[] bytes) {
        int n = Math.min(bytes.length, Math.max(capacity, 0));
        if (n > 0) {
            MemorySegment.copy(bytes, 0, out.reinterpret(capacity), JAVA_BYTE, 0, n);
        }
        return bytes.length;
    }

    private static byte[] bytes(MemorySegment data, int length) {
        return length <= 0 ? new byte[0] : data.reinterpret(length).toArray(JAVA_BYTE);
    }

    static int playerOpLevel(int id) {
        FakePlayer player = PLAYERS.get(id);
        return player == null ? -1 : OPS.getOrDefault(player.uuid, 0);
    }

    static int playerSetOpLevel(int id, int level) {
        FakePlayer player = PLAYERS.get(id);
        if (player == null) {
            return -1;
        }
        if (level <= 0) {
            OPS.remove(player.uuid);
        } else {
            OPS.put(player.uuid, level);
        }
        return 0;
    }

    static int playerState(int id, MemorySegment out) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        MemorySegment.copy(state(id), 0, out.reinterpret(8L * 16), JAVA_LONG, 0, 16);
        return 0;
    }

    static int playerSetState(int id, int field, long value) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        if (field == Abi.STATE_REFRESH_COMMANDS) {
            COMMAND_REFRESHES.incrementAndGet();
            return 0;
        }
        if (field < 0 || field >= 16 || field == Abi.STATE_MAX_HEALTH || field == Abi.STATE_PING
                || field == Abi.STATE_VIEW_DISTANCE || field == Abi.STATE_PREVIOUS_GAME_MODE) {
            return -2;
        }
        long[] s = state(id);
        synchronized (s) {
            if (field == Abi.STATE_GAME_MODE && s[0] != value) {
                s[1] = s[0];
            }
            s[field] = value;
        }
        return 0;
    }

    static int playerAddress(int id, MemorySegment out, int capacity) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        return fill(out, capacity, new byte[] {127, 0, 0, 1, 0x63, (byte) 0xdd});
    }

    static int playerClientInfo(int id, int kind, MemorySegment out, int capacity) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        String value = switch (kind) {
            case 0 -> "en_gb";
            case 1 -> "vanilla";
            case 2 -> "play.example.net:25565";
            case Abi.INFO_CHANNELS -> LISTED.getOrDefault(id, "");
            default -> null;
        };
        return value == null ? -1 : fill(out, capacity, value.getBytes(StandardCharsets.UTF_8));
    }

    static int playerSendUi(int id, int kind, MemorySegment data, int length) {
        // Links without a player are the server links.
        if (!PLAYERS.containsKey(id) && !(id < 0 && kind == Abi.UI_LINKS)) {
            return -1;
        }
        UI.add(new Ui(id, kind, bytes(data, length)));
        return 0;
    }

    static int playerPluginMessage(int id, MemorySegment channel, int channelLength, MemorySegment data, int length) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        PAYLOADS.add(new Payload(id, utf8(channel, channelLength), bytes(data, length)));
        return 0;
    }

    static int playerScoreboardOps(int id, MemorySegment ops, int length) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        byte[] data = bytes(ops, length);
        SCOREBOARD_OPS.add(data);
        SCOREBOARD_SENT.add(new Ops(id, data));
        return 0;
    }

    private static byte[][] container(int id, int container) {
        int size = switch (container) {
            case 0 -> 41;
            case 1 -> 27;
            case 3 -> 1;
            case 4 -> 5;
            default -> 0;
        };
        return CONTAINERS.computeIfAbsent(id + ":" + container, k -> {
            byte[][] slots = new byte[size][];
            for (int i = 0; i < size; i++) {
                slots[i] = new byte[0];
            }
            return slots;
        });
    }

    static int playerInventoryRead(int id, int container, MemorySegment out, int capacity) {
        if (!PLAYERS.containsKey(id) || container < 0 || container > 4) {
            return -1;
        }
        byte[][] slots = container(id, container);
        Wire.Writer writer = new Wire.Writer().i32(slots.length);
        for (byte[] slot : slots) {
            writer.bytes(slot);
        }
        return fill(out, capacity, writer.toBytes());
    }

    static int playerInventoryWrite(int id, int container, int slot, MemorySegment item, int length) {
        if (!PLAYERS.containsKey(id)) {
            return -1;
        }
        byte[][] slots = container(id, container);
        if (slot < 0 || slot >= slots.length) {
            return -2;
        }
        slots[slot] = bytes(item, length);
        return 0;
    }

    static long blockKey(int x, int y, int z) {
        return ((long) x & 0x3FFFFFF) << 38 | ((long) z & 0x3FFFFFF) << 12 | (y & 0xFFF);
    }

    static int worldBlockStates(int world, MemorySegment positions, int count, MemorySegment out) {
        if (world != 0) {
            return -1;
        }
        // Block reads only answer on the Server thread.
        if (!ServerThread.isCurrent()) {
            BLOCK_READS_OFF_THREAD.incrementAndGet();
            return -2;
        }
        MemorySegment pos = positions.reinterpret(12L * count);
        MemorySegment states = out.reinterpret(4L * count);
        for (int i = 0; i < count; i++) {
            int x = pos.getAtIndex(JAVA_INT, 3L * i);
            int y = pos.getAtIndex(JAVA_INT, 3L * i + 1);
            int z = pos.getAtIndex(JAVA_INT, 3L * i + 2);
            Integer set = BLOCKS.get(blockKey(x, y, z));
            int state = set != null ? set : y < 63 ? STONE : y == 63 ? GRASS_BLOCK : AIR;
            states.setAtIndex(JAVA_INT, i, state);
        }
        return 0;
    }

    static int worldSetBlocks(int world, MemorySegment records, int count, int flags) {
        if (world != 0) {
            return -1;
        }
        MemorySegment recs = records.reinterpret(16L * count);
        for (int i = 0; i < count; i++) {
            BLOCKS.put(blockKey(recs.getAtIndex(JAVA_INT, 4L * i), recs.getAtIndex(JAVA_INT, 4L * i + 1),
                    recs.getAtIndex(JAVA_INT, 4L * i + 2)), recs.getAtIndex(JAVA_INT, 4L * i + 3));
        }
        return 0;
    }

    static int worldInfo(int world, MemorySegment out) {
        if (world != 0) {
            return -1;
        }
        synchronized (WORLD) {
            MemorySegment.copy(WORLD, 0, out.reinterpret(8L * 16), JAVA_LONG, 0, 16);
        }
        return 0;
    }

    static int worldSetInfo(int world, int field, long value) {
        if (world != 0) {
            return -1;
        }
        if (field < 0 || field > 12 || field == Abi.WORLD_SEED || (field >= 9 && field <= 11)) {
            return -2;
        }
        synchronized (WORLD) {
            WORLD[field] = value;
        }
        return 0;
    }

    static int worldLoadedChunks(int world, MemorySegment out, int capacity) {
        if (world != 0) {
            return -1;
        }
        List<Long> keys = new ArrayList<>();
        for (int x = -2; x <= 2; x++) {
            for (int z = -2; z <= 2; z++) {
                keys.add(((long) x & 0xFFFFFFFFL) | ((long) z << 32));
            }
        }
        MemorySegment view = out.reinterpret(8L * Math.max(capacity, 0));
        for (int i = 0; i < keys.size() && i < capacity; i++) {
            view.setAtIndex(JAVA_LONG, i, keys.get(i));
        }
        return keys.size();
    }

    static int registrySnapshot(MemorySegment name, int length, MemorySegment out, int capacity) {
        Wire.Writer w = new Wire.Writer();
        switch (utf8(name, length)) {
            case "minecraft:block" -> {
                block(w, "minecraft:air", 0, 1, 0, 2);
                block(w, "minecraft:stone", 1, 1, 1, 1);
                block(w, "minecraft:grass_block", 2, 2, 3, 1);
                block(w, "minecraft:dirt", 4, 1, 4, 1);
                block(w, "minecraft:gold_block", 5, 1, 5, 1);
                block(w, "minecraft:jukebox", 6, 4, 9, 1);
                block(w, "minecraft:ice_crystal", 10, 12, 19, 0);
                block(w, "minecraft:icicle", 22, 40, 49, 0);
                block(w, "minecraft:lectern", 62, 2, 63, 1);
                block(w, "minecraft:oak_sign", 64, 1, 64, 0);
                block(w, "minecraft:trial_spawner", 65, 1, 65, 1);
                block(w, "minecraft:white_wool", 66, 1, 66, 1);
                block(w, "minecraft:red_wool", 67, 1, 67, 1);
            }
            case "minecraft:item" -> {
                item(w, "minecraft:air", 64, 0, 0);
                item(w, "minecraft:stone", 64, 0, 1);
                item(w, "minecraft:diamond_sword", 1, 1561, -1);
                item(w, "minecraft:ender_pearl", 16, 0, -1);
                item(w, "minecraft:gold_block", 64, 0, 4);
                item(w, "minecraft:ice_ball", 16, 0, -1);
                item(w, "minecraft:jukebox", 64, 0, 5);
                item(w, "minecraft:splash_potion", 1, 0, -1);
            }
            case "magnetite:block_properties" -> {
                String[] bool = {"true", "false"};
                properties(w, "minecraft:air");
                properties(w, "minecraft:stone");
                properties(w, "minecraft:grass_block", "snowy", bool);
                properties(w, "minecraft:dirt");
                properties(w, "minecraft:gold_block");
                properties(w, "minecraft:jukebox", "has_record", bool, "playlist_mode", bool);
                properties(w, "minecraft:ice_crystal", "facing",
                        new String[] {"north", "east", "south", "west", "up", "down"}, "waterlogged", bool);
                properties(w, "minecraft:icicle", "attached", bool, "thickness",
                        new String[] {"tip_merge", "tip", "frustum", "middle", "base"}, "vertical_direction",
                        new String[] {"up", "down"}, "waterlogged", bool);
                properties(w, "minecraft:lectern", "has_book", bool);
                properties(w, "minecraft:oak_sign");
                properties(w, "minecraft:trial_spawner");
                properties(w, "minecraft:white_wool");
                properties(w, "minecraft:red_wool");
            }
            default -> {
                return -1;
            }
        }
        return fill(out, capacity, w.toBytes());
    }

    private static void block(Wire.Writer w, String key, int first, int count, int defaultState, int flags) {
        w.text(key).i32(5).i32(first).i32(count).i32(defaultState).i32(flags).i32(0);
    }

    // A block with property names.
    private static void properties(Wire.Writer w, String key, Object... pairs) {
        w.text(key).i32(pairs.length / 2);
        for (int i = 0; i < pairs.length; i += 2) {
            String[] values = (String[]) pairs[i + 1];
            w.text((String) pairs[i]).i32(values.length);
            for (String v : values) {
                w.text(v);
            }
        }
    }

    private static void item(Wire.Writer w, String key, int stack, int damage, int block) {
        w.text(key).i32(3).i32(stack).i32(damage).i32(block);
    }

    // A block of every block entity type.
    private static final String BLOCK_ENTITIES = """
            white_banner banner;barrel barrel;beacon beacon;beehive beehive;bell bell;
            blast_furnace blast_furnace;brewing_stand brewing_stand;suspicious_sand brushable_block;
            calibrated_sculk_sensor calibrated_sculk_sensor;campfire campfire;chest chest;
            chiseled_bookshelf chiseled_bookshelf;command_block command_block;comparator comparator;
            conduit conduit;copper_golem_statue copper_golem_statue;crafter crafter;
            creaking_heart creaking_heart;daylight_detector daylight_detector;decorated_pot decorated_pot;
            dispenser dispenser;dropper dropper;enchanting_table enchanting_table;end_gateway end_gateway;
            ender_chest ender_chest;furnace furnace;oak_hanging_sign hanging_sign;hopper hopper;jigsaw jigsaw;
            jukebox jukebox;lectern lectern;spawner mob_spawner;moving_piston piston;
            potent_sulfur potent_sulfur;sculk_catalyst sculk_catalyst;sculk_sensor sculk_sensor;
            sculk_shrieker sculk_shrieker;oak_shelf shelf;shulker_box shulker_box;oak_sign sign;
            player_head skull;smoker smoker;structure_block structure_block;test_block test_block;
            test_instance_block test_instance_block;trapped_chest trapped_chest;trial_spawner trial_spawner;
            vault vault;
            """;

    static volatile boolean packTags;

    static int tagSnapshot(MemorySegment name, int length, MemorySegment out, int capacity) {
        Wire.Writer w = new Wire.Writer();
        switch (utf8(name, length)) {
            case "minecraft:block" -> {
                w.text("minecraft:mineable/pickaxe").i32(1).i32(1);
                w.text("minecraft:dirt").i32(2).i32(2).i32(3);
            }
            case "minecraft:item" -> {
                w.text("minecraft:swords").i32(1).i32(2);
                if (packTags) {
                    w.text("shop:fuel").i32(1).i32(2);
                }
            }
            default -> {
                return -1;
            }
        }
        return fill(out, capacity, w.toBytes());
    }

    static int nextEntityId() {
        return NEXT_ENTITY.getAndIncrement();
    }

    static int tickTimes(MemorySegment out, int capacity) {
        long[] times = {2_000_000, 3_000_000, 1_000_000};
        MemorySegment view = out.reinterpret(8L * Math.max(capacity, 0));
        for (int i = 0; i < times.length && i < capacity; i++) {
            view.setAtIndex(JAVA_LONG, i, times[i]);
        }
        return times.length;
    }

    static void requestShutdown(MemorySegment json, int length) {
        SHUTDOWNS.add(utf8(json, length));
    }

    static int accountLists(int list, MemorySegment out, int capacity) {
        if (list < 0 || list > 3) {
            return -1;
        }
        Wire.Writer w = new Wire.Writer();
        for (String[] record : LISTS.computeIfAbsent(list, k -> new CopyOnWriteArrayList<>())) {
            for (String field : record) {
                w.text(field);
            }
        }
        return fill(out, capacity, w.toBytes());
    }

    /** Player menu ops as sent. */
    static final List<Object[]> MENU_OPS = new CopyOnWriteArrayList<>();
    /** Menu view answers by player. */
    static final Map<Integer, byte[]> MENU_VIEWS = new ConcurrentHashMap<>();
    /** Answers the loot op. */
    static volatile UnaryOperator<byte[]> loot = request -> null;
    /** Answers the ops that read and write containers. */
    static volatile BiFunction<Integer, Wire.Reader, byte[]> containers = (op, request) -> null;

    /** Answers the ops that read mobs. */
    static volatile BiFunction<Integer, Wire.Reader, byte[]> mobs = (op, request) -> null;

    static int playerMenu(int id, int op, MemorySegment data, int length) {
        MENU_OPS.add(new Object[] {id, op, bytes(data, length)});
        return 0;
    }

    /** The load level every chunk has. */
    static volatile int loadLevel;

    // The host call stub.
    /** The answer to a recipe list call. */
    static volatile byte[] recipes = new Wire.Writer().i32(0).toBytes();

    static int hostCall(int op, int world, MemorySegment in, int length, MemorySegment out, int capacity) {
        Wire.Reader request = new Wire.Reader(bytes(in, length));
        if (op == HostCall.PLAYER_DATA && request.i32() == -1 && request.i32() == 8) {
            return fill(out, capacity, new Wire.Writer().i64(1).i32(1).text("minecraft:story/root").toBytes());
        }
        if (op == LOG_LINE) {
            int level = request.i32();
            LOG_THREADS.add(request.text());
            log(level, request.text());
            return 0;
        }
        if (op == HostCall.RECIPE && request.i32() == 3) {
            return fill(out, capacity, recipes);
        }
        if (op == HostCall.LOOT) {
            byte[] answer = loot.apply(bytes(in, length));
            return answer == null ? -1 : fill(out, capacity, answer);
        }
        if (op == HostCall.BLOCK_ITEMS || op == HostCall.BLOCK_SLOT_SET || op == HostCall.THING_ITEMS) {
            byte[] answer = containers.apply(op, request);
            return answer == null ? Abi.UNSUPPORTED : fill(out, capacity, answer);
        }
        if (op == HostCall.MOB_GET || op == HostCall.MOB_STATE || op == HostCall.THING_STATE) {
            byte[] answer = mobs.apply(op, request);
            return answer == null ? Abi.UNSUPPORTED : fill(out, capacity, answer);
        }
        if (op == HostCall.TABLE && request.i32() == 1) {
            String[] pairs = BLOCK_ENTITIES.replace("\n", "").split(";");
            Wire.Writer kinds = new Wire.Writer().i32(pairs.length);
            for (String pair : pairs) {
                String[] names = pair.split(" ");
                kinds.text("minecraft:" + names[0]).text("minecraft:" + names[1]);
            }
            return fill(out, capacity, kinds.toBytes());
        }
        if (op == HostCall.CHUNK && request.i32() == 11) {
            return fill(out, capacity, new Wire.Writer().i32(loadLevel).toBytes());
        }
        if (op == HostCall.ITEM && request.i32() == 10) {
            // No stack has a component.
            return fill(out, capacity, new Wire.Writer().i32(0).i32(0).toBytes());
        }
        if (op == HostCall.WORLD_QUERIES) {
            return request.i32() == 6 ? fill(out, capacity, numbered()) : Abi.UNSUPPORTED;
        }
        if (op == HostCall.WORLD_SETTINGS) {
            return clock(request, out, capacity);
        }
        if (op == PACKET_SERVICE) {
            return packetService(request, out, capacity);
        }
        if (op == SNAPSHOTS) {
            byte[] answer = snapshots.apply(world, request);
            return answer == null ? NOT_NOW : fill(out, capacity, answer);
        }
        if (op == BLOCK_BATCH) {
            byte[] answer = batches.apply(world, request);
            return answer == null ? -1 : fill(out, capacity, answer);
        }
        if (op == TILES) {
            byte[] answer = tiles.apply(world, request);
            return answer == null ? NOT_NOW : fill(out, capacity, answer);
        }
        if (op == HostCall.NOTICE) {
            byte[] answer = notices.apply(request);
            return answer == null ? Abi.UNSUPPORTED : fill(out, capacity, answer);
        }
        if (op == METRICS) {
            byte[] answer = metrics.apply(request);
            return answer == null ? -1 : fill(out, capacity, answer);
        }
        if (op == HostCall.SERVER) {
            return server(bytes(in, length), out, capacity);
        }
        if (op == HostCall.CONFIGURING) {
            ORDERS.add(bytes(in, length));
            return fill(out, capacity, new Wire.Writer().i32(1).toBytes());
        }
        if (op != HostCall.MENU_VIEW) {
            return Abi.UNSUPPORTED;
        }
        int id = new Wire.Reader(bytes(in, length)).i32();
        byte[] closed = new Wire.Writer().i32(0).i32(0).i32(0).text("").i32(0).i32(0).i32(0).i32(0).i32(0).toBytes();
        return fill(out, capacity, MENU_VIEWS.getOrDefault(id, closed));
    }

    // Blocks and items under the numbers of old versions.
    private static byte[] numbered() {
        int[][] blocks = {{0, 0, AIR}, {1, 0, STONE}, {2, 0, GRASS_BLOCK}, {3, 0, DIRT}, {41, 0, GOLD_BLOCK},
            {35, 0, 66}, {35, 14, 67}, {84, 0, 9}, {84, 1, 7}};
        Wire.Writer w = new Wire.Writer().i32(blocks.length);
        for (int[] block : blocks) {
            w.i32(block[0] << 4 | block[1]).i32(block[2]);
        }
        w.i32(5).i32(1).i32(0).text("minecraft:stone").i32(35).i32(0).text("minecraft:white_wool");
        w.i32(35).i32(14).text("minecraft:red_wool").i32(84).i32(0).text("minecraft:jukebox");
        return w.i32(276).i32(0).text("minecraft:diamond_sword").toBytes();
    }

    // Reads or sets a clock. The world record shows the first one.
    private static int clock(Wire.Reader request, MemorySegment out, int capacity) {
        int kind = request.i32();
        if (kind != 4 && kind != 5) {
            return Abi.UNSUPPORTED;
        }
        int index = request.i32();
        synchronized (WORLD) {
            long[] clock = CLOCKS[index];
            clock[0] = index == 0 ? WORLD[Abi.WORLD_DAY_TIME] : clock[0];
            if (kind == 5) {
                clock[request.i32()] = request.i64();
                WORLD[Abi.WORLD_DAY_TIME] = CLOCKS[0][0];
                return 0;
            }
            return fill(out, capacity, new Wire.Writer().i64(clock[0]).i32((int) clock[1]).i32((int) clock[2]).toBytes());
        }
    }

    private static final int PACKET_SERVICE = 169;
    private static final int METRICS = 170;
    private static final int BLOCK_BATCH = 171;
    private static final int SNAPSHOTS = 172;
    private static final int TILES = 174;
    private static final int NOT_NOW = -2;

    /** Answers the snapshot call. Null means that only the Server thread can look. */
    static volatile BiFunction<Integer, Wire.Reader, byte @Nullable []> snapshots = (world, request) -> null;

    /** Answers the tile call. Null means that only the Server thread can look. */
    static volatile BiFunction<Integer, Wire.Reader, byte @Nullable []> tiles = (world, request) -> null;

    /** Answers the block batch call. */
    static volatile BiFunction<Integer, Wire.Reader, byte @Nullable []> batches = (world, request) -> null;

    /** Answers the metrics call. */
    static volatile Function<Wire.Reader, byte @Nullable []> metrics = request -> null;

    /** Answers the join and quit message call. */
    static volatile Function<Wire.Reader, byte @Nullable []> notices = request -> null;

    private static final String[][] PACKETS = {{"login", "serverbound", "hello"}, {"play", "serverbound", "chat"},
        {"play", "clientbound", "bundle", "sound", "motion"}};
    private static final int PLAY = 4;
    private static final int[][][] WANTED = new int[PLAY + 1][2][0];

    /** The play packets listeners want in one direction. */
    static int[] wanted(int direction) {
        return wanted(PLAY, direction);
    }

    /** The packets of a state listeners want in one direction. */
    static int[] wanted(int state, int direction) {
        return WANTED[state][direction].clone();
    }

    // A few packets by their names.
    private static int packetService(Wire.Reader request, MemorySegment out, int capacity) {
        int sub = request.i32();
        if (sub == 1) {
            int state = request.i32();
            int direction = request.i32();
            int[] ids = new int[request.i32()];
            Arrays.setAll(ids, i -> request.i32());
            WANTED[state][direction] = ids;
            return 0;
        }
        Wire.Writer names = new Wire.Writer().i32(PACKETS.length);
        for (String[] packets : PACKETS) {
            names.text(packets[0]).text(packets[1]).i32(packets.length - 2);
            for (int i = 2; i < packets.length; i++) {
                names.text(packets[i]);
            }
        }
        return fill(out, capacity, names.toBytes());
    }

    // Registry entries and the scoreboard of the server.
    private static int server(byte[] all, MemorySegment out, int capacity) {
        Wire.Reader request = new Wire.Reader(all);
        int sub = request.i32();
        if (sub == 17) {
            return fill(out, capacity, new Wire.Writer().text(ENTRIES.getOrDefault(request.text() + " " + request.text(),
                    "")).toBytes());
        }
        if (sub == 5 || sub == 34) {
            return fill(out, capacity, new Wire.Writer().i32(1).toBytes());
        }
        if (sub == 29) {
            announced = request.text();
            return 0;
        }
        if (sub == 30) {
            return worldData(request, out, capacity);
        }
        if (sub != 23) {
            return Abi.UNSUPPORTED;
        }
        int mode = request.i32();
        if (mode == 0) {
            int seen = request.i32();
            byte[] news = seen < BOARD_NEWS.size() ? BOARD_NEWS.get(seen) : null;
            return news == null ? 0 : fill(out, capacity, new Wire.Writer().i32(seen + 1).raw(news).toBytes());
        }
        BOARD_WORK.add(new Ops(mode, Arrays.copyOfRange(all, 8, all.length)));
        return 0;
    }

    // The data plugins stored on worlds.
    private static int worldData(Wire.Reader request, MemorySegment out, int capacity) {
        int action = request.i32();
        if (action == 0) {
            return Abi.UNSUPPORTED;
        }
        int world = request.i32();
        if (action == 2) {
            WORLD_VALUES.put(world, request.bytes());
            return 0;
        }
        byte[] saved = WORLD_VALUES.getOrDefault(world, new byte[0]);
        return fill(out, capacity, new Wire.Writer().bytes(saved).toBytes());
    }

    static int accountListEdit(int list, int op, MemorySegment record, int length) {
        if (list < 0 || list > 3) {
            return -1;
        }
        Wire.Reader r = new Wire.Reader(bytes(record, length));
        String[] fields = new String[7];
        for (int i = 0; i < 7; i++) {
            fields[i] = r.hasMore() ? r.text() : "";
        }
        List<String[]> entries = LISTS.computeIfAbsent(list, k -> new CopyOnWriteArrayList<>());
        boolean present = entries.removeIf(e -> e[0].equalsIgnoreCase(fields[0]));
        if (op == 0) {
            entries.add(fields);
            if (list == 0) {
                OPS.put(UUID.fromString(fields[0]), fields[2].isEmpty() ? 4 : Integer.parseInt(fields[2]));
            }
            return 0;
        }
        if (list == 0 && present) {
            OPS.remove(UUID.fromString(fields[0]));
        }
        return present ? 0 : 1;
    }
}
