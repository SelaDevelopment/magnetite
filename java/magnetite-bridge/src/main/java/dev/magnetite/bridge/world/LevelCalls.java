package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.Axis;
import org.bukkit.Color;
import org.bukkit.Effect;
import org.bukkit.JukeboxSong;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.block.BlockFace;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.Entity;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Host calls behind the general World, Block, Chunk and BlockType methods, ops 85 to 91. */
public final class LevelCalls {

    /** Fact bit, lava can set the block alight. */
    public static final int FLAMMABLE = 1;
    /** Fact bit, fire can burn the block away. */
    public static final int BURNABLE = 2;
    /** Fact bit, the block falls like sand. */
    public static final int GRAVITY = 4;
    /** Fact bit, the block class handles a use. */
    public static final int INTERACTABLE = 8;
    /** Fact bit, the block has collision. */
    public static final int COLLISION = 16;
    /** Fact bit, the default state conducts redstone like a full block. */
    public static final int OCCLUDING = 32;
    /** Fact bit, drops need the right tool. */
    public static final int REQUIRES_TOOL = 64;

    // Kinds of the block query, action, world action, chunk, locate and settings operations.
    private static final int Q_POWER = 0;
    private static final int Q_BREAK_SPEED = 1;
    private static final int Q_CAN_PLACE = 2;
    private static final int Q_TOOL = 3;
    private static final int Q_SUFFOCATING = 4;
    private static final int Q_CLIMATE = 5;
    private static final int W_LIGHTNING = 0;
    private static final int W_EXPLODE = 1;
    private static final int W_LEVEL_EVENT = 2;
    private static final int W_GAME_EVENT = 3;
    private static final int S_SPAWN = 0;
    private static final int S_SET_SPAWN = 1;
    private static final int S_SAVE = 2;
    private static final int S_HARDCORE = 3;

    /** Bone meal on a block face. */
    public static final int ACT_BONE_MEAL = 0;
    /** A scheduled block tick. */
    public static final int ACT_TICK = 1;
    /** A random block tick. */
    public static final int ACT_RANDOM_TICK = 2;
    /** A fluid tick. */
    public static final int ACT_FLUID_TICK = 3;
    /** A configured tree feature. */
    static final int ACT_TREE = 4;
    /** World action kind, the lightning rod near a block. */
    static final int W_LIGHTNING_ROD = 4;
    /** World action kind, where a thunderstorm strikes near a block. */
    static final int W_LIGHTNING_TARGET = 5;
    /** Settings kind, reads the day clock rate. */
    static final int S_CLOCK_RATE = 4;
    /** Settings kind, sets the day clock rate. */
    static final int S_SET_CLOCK_RATE = 5;
    /** Settings kind, reads the clear, rain and thunder timers. */
    static final int S_WEATHER = 6;
    /** Settings kind, sets one weather timer. */
    static final int S_SET_WEATHER_TIME = 7;

    /** Chunk kind, tells whether a chunk is forced. */
    static final int C_FORCED = 0;
    /** Chunk kind, forces or frees a chunk. */
    static final int C_SET_FORCED = 1;
    /** Chunk kind, lists the forced chunks. */
    static final int C_FORCED_LIST = 2;
    /** Chunk kind, adds a plugin ticket. */
    static final int C_TICKET_ADD = 3;
    /** Chunk kind, removes a plugin ticket. */
    static final int C_TICKET_REMOVE = 4;
    /** Chunk kind, removes every ticket of a plugin. */
    static final int C_TICKETS_CLEAR = 5;
    /** Chunk kind, lists the plugin tickets. */
    static final int C_TICKET_LIST = 6;
    /** Chunk kind, unloads a chunk. */
    static final int C_UNLOAD = 7;
    /** Chunk kind, loads a chunk. */
    static final int C_LOAD = 8;
    /** Chunk kind, reads the inhabited time. */
    static final int C_INHABITED = 9;
    /** Chunk kind, sets the inhabited time. */
    static final int C_SET_INHABITED = 10;
    /** Chunk kind, reads the load level. */
    static final int C_LOAD_LEVEL = 11;
    /** Chunk kind, reads the plugin data. */
    static final int C_VALUES = 12;
    /** Chunk kind, writes the plugin data. */
    static final int C_SET_VALUES = 13;
    /** Chunk kind, tells whether a chunk was generated. */
    static final int C_GENERATED = 14;

    /** Locate kind, structures by name or tag. */
    static final int L_STRUCTURES = 0;
    /** Locate kind, structures by structure type. */
    static final int L_STRUCTURE_TYPE = 1;
    /** Locate kind, biomes. */
    static final int L_BIOME = 2;
    /** Locate kind, points of interest. */
    static final int L_POI = 3;

    private static volatile @Nullable Map<NamespacedKey, Facts> facts;

    private LevelCalls() {
    }

    /** Facts of a block type shared by its states, with the push reaction in vanilla order. */
    public record Facts(float hardness, float resistance, float friction, float speed, float jump, int flags,
            int push, String instrument) {

        /** Tells whether a fact bit is set. */
        public boolean has(int bit) {
            return (flags & bit) != 0;
        }
    }

    /** Returns the facts of a block, read from Rust once, or null when Rust cannot answer. */
    public static @Nullable Facts facts(NamespacedKey block) {
        Map<NamespacedKey, Facts> known = facts;
        if (known == null) {
            HostCall.Result r = HostCall.call(HostCall.BLOCK_FACTS, 0, new byte[0]);
            if (!r.ok()) {
                return null;
            }
            Map<NamespacedKey, Facts> all = new HashMap<>();
            Wire.Reader in = r.reader();
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                NamespacedKey key = NamespacedKey.fromString(in.text());
                float[] v = new float[5];
                for (int j = 0; j < 5; j++) {
                    v[j] = Float.intBitsToFloat(in.i32());
                }
                Facts f = new Facts(v[0], v[1], v[2], v[3], v[4], in.i32(), in.i32(), in.text());
                if (key != null) {
                    all.put(key, f);
                }
            }
            known = Map.copyOf(all);
            facts = known;
        }
        return known.get(block);
    }

    /** Returns the index of a face, six for the block, or minus one for faces between axes. */
    static int face(BlockFace face) {
        return switch (face) {
            case DOWN -> 0;
            case UP -> 1;
            case NORTH -> 2;
            case SOUTH -> 3;
            case WEST -> 4;
            case EAST -> 5;
            case SELF -> 6;
            default -> -1;
        };
    }

    private static Wire.Writer at(int kind, int x, int y, int z) {
        return new Wire.Writer().i32(kind).i32(x).i32(y).i32(z);
    }

    private static int[] block(int x, int y, int z) {
        return new int[] {x, y, z};
    }

    /** Reads the redstone power facts of a block. */
    static int[] power(MagnetiteWorld world, int x, int y, int z, int face) {
        HostCall.Result r = world.call(HostCall.BLOCK_QUERY, at(Q_POWER, x, y, z).i32(face).toBytes(), block(x, y, z));
        int[] out = new int[5];
        if (r.ok()) {
            Wire.Reader in = r.reader();
            for (int i = 0; i < 5; i++) {
                out[i] = in.i32();
            }
        }
        return out;
    }

    /** Reads the break progress per tick a player makes on a block, zero if Rust cannot say. */
    static float breakSpeed(MagnetiteWorld world, int x, int y, int z, int player) {
        HostCall.Result r = world.call(HostCall.BLOCK_QUERY, at(Q_BREAK_SPEED, x, y, z).i32(player).toBytes(),
                block(x, y, z));
        return r.ok() ? Float.intBitsToFloat(r.reader().i32()) : 0;
    }

    /** Tells whether a state may stay at a block. */
    static boolean canPlace(MagnetiteWorld world, int x, int y, int z, int state) {
        HostCall.Result r = world.call(HostCall.BLOCK_QUERY, at(Q_CAN_PLACE, x, y, z).i32(state).toBytes(),
                block(x, y, z));
        return r.ok() && r.reader().i32() != 0;
    }

    /** Tells whether a tool gets the drops of a state. */
    static boolean preferredTool(int state, @Nullable ItemStack tool) {
        HostCall.Result r = HostCall.call(HostCall.BLOCK_QUERY, 0,
                new Wire.Writer().i32(Q_TOOL).i32(state).bytes(ItemCodec.encode(tool)).toBytes());
        return r.ok() && r.reader().i32() != 0;
    }

    /** Tells whether a state suffocates entities inside it. */
    static boolean suffocating(int state) {
        HostCall.Result r = HostCall.call(HostCall.BLOCK_QUERY, 0, new Wire.Writer().i32(Q_SUFFOCATING).i32(state)
                .toBytes());
        return r.ok() && r.reader().i32() != 0;
    }

    /** Reads the biome id, temperature and downfall of the biome stored at a block. */
    static double @Nullable [] climate(MagnetiteWorld world, int x, int y, int z) {
        return climate(world, at(Q_CLIMATE, x, y, z), block(x, y, z));
    }

    /** Reads the climate a biome has at a block for a sea level, without reading the world. */
    static double @Nullable [] climate(MagnetiteWorld world, int x, int y, int z, int biome, int seaLevel) {
        return climate(world, at(Q_CLIMATE, x, y, z).i32(biome).i32(seaLevel), block(x, y, z));
    }

    private static double @Nullable [] climate(MagnetiteWorld world, Wire.Writer query, int[] at) {
        HostCall.Result r = world.call(HostCall.BLOCK_QUERY, query.toBytes(), at);
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return new double[] {in.i32(), Double.longBitsToDouble(in.i64()), Double.longBitsToDouble(in.i64())};
    }

    /** Runs bone meal or a tick on a block. */
    static boolean act(MagnetiteWorld world, int kind, int x, int y, int z, int face) {
        HostCall.Result r = world.call(HostCall.BLOCK_ACT, at(kind, x, y, z).i32(face).toBytes(), block(x, y, z));
        return r.ok() && r.reader().i32() != 0;
    }

    private static Wire.Writer dbl(Wire.Writer w, double v) {
        return w.i64(Double.doubleToLongBits(v));
    }

    /** Strikes a lightning bolt, visual only when it just flashes. */
    static @Nullable Entity lightning(MagnetiteWorld world, Location at, boolean visual) {
        Wire.Writer w = new Wire.Writer().i32(W_LIGHTNING);
        dbl(dbl(dbl(w, at.getX()), at.getY()), at.getZ()).i32(visual ? 1 : 0);
        HostCall.Result r = HostCall.call(HostCall.WORLD_ACT, world.rustId(), w.toBytes());
        return r.ok() ? MagnetiteMob.fromRecord(r.reader()) : null;
    }

    /** Makes an explosion, returning false when a rule or a plugin stopped it. */
    static boolean explode(MagnetiteWorld world, double x, double y, double z, float power, boolean fire,
            boolean breaks, int source, boolean spare) {
        Wire.Writer w = new Wire.Writer().i32(W_EXPLODE);
        dbl(dbl(dbl(dbl(w, x), y), z), power).i32(fire ? 1 : 0).i32(breaks ? 1 : 0).i32(source).i32(spare ? 1 : 0);
        HostCall.Result r = world.call(HostCall.WORLD_ACT, w.toBytes(), block((int) Math.floor(x), (int) Math.floor(y),
                (int) Math.floor(z)));
        return r.ok() && r.reader().i32() != 0;
    }

    /** Sends a vanilla level event, with a negative radius reaching every player of the world. */
    static void levelEvent(int world, int event, int x, int y, int z, int data, double radius, int target,
            String song) {
        Wire.Writer w = at(W_LEVEL_EVENT, event, x, y).i32(z).i32(data).i32(0);
        dbl(w, radius).i32(target).text(song);
        HostCall.call(HostCall.WORLD_ACT, world, w.toBytes());
    }

    /** Emits a vanilla game event. */
    static void gameEvent(MagnetiteWorld world, String key, double x, double y, double z, int source) {
        Wire.Writer w = new Wire.Writer().i32(W_GAME_EVENT).text(key);
        dbl(dbl(dbl(w, x), y), z).i32(source);
        HostCall.call(HostCall.WORLD_ACT, world.rustId(), w.toBytes());
    }

    static HostCall.Result chunk(MagnetiteWorld world, int kind, int x, int z, Wire.@Nullable Writer rest) {
        Wire.Writer w = new Wire.Writer().i32(kind).i32(x).i32(z);
        if (rest != null) {
            w.raw(rest.toBytes());
        }
        return world.call(HostCall.CHUNK, w.toBytes(), new int[] {x << 4, 0, z << 4});
    }

    /** A located structure or biome. */
    record Found(int x, int y, int z, String name) {
    }

    /** Finds the nearest structure or biome, or null when there is none. */
    static @Nullable Found locate(MagnetiteWorld world, int kind, Location origin, int radius, int[] extra,
            List<String> names) {
        Wire.Writer w = at(kind, origin.getBlockX(), origin.getBlockY(), origin.getBlockZ()).i32(radius);
        for (int v : extra) {
            w.i32(v);
        }
        w.i32(names.size());
        for (String n : names) {
            w.text(n);
        }
        HostCall.Result r = world.call(HostCall.LOCATE, w.toBytes(),
                block(origin.getBlockX(), origin.getBlockY(), origin.getBlockZ()));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        return new Found(in.i32(), in.i32(), in.i32(), in.text());
    }

    /** Spawn settings of a world, with limits of minus one meaning the vanilla cap. */
    record Spawn(int[] limits, int[] vanilla, long[] ticks, int flags) {
    }

    /** Reads the spawn settings of a world, vanilla ones when Rust cannot answer. */
    static Spawn spawn(MagnetiteWorld world) {
        int[] limits = new int[7];
        int[] vanilla = {70, 10, 15, 5, 5, 5, 20};
        long[] ticks = {1, 400, 1, 1, 1, 1, 1};
        Arrays.fill(limits, -1);
        HostCall.Result r = HostCall.call(HostCall.WORLD_SETTINGS, world.rustId(), new Wire.Writer().i32(S_SPAWN)
                .toBytes());
        if (!r.ok()) {
            return new Spawn(limits, vanilla, ticks, 3);
        }
        Wire.Reader in = r.reader();
        for (int i = 0; i < 7; i++) {
            limits[i] = in.i32();
            vanilla[i] = in.i32();
            ticks[i] = in.i64();
        }
        return new Spawn(limits, vanilla, ticks, in.i32());
    }

    /** Changes one spawn setting, with field zero limit, one ticks and two flags. */
    static void setSpawn(MagnetiteWorld world, int field, int category, long value) {
        HostCall.call(HostCall.WORLD_SETTINGS, world.rustId(),
                new Wire.Writer().i32(S_SET_SPAWN).i32(field).i32(category).i64(value).toBytes());
    }

    /** Saves the worlds, optionally waiting for the files. */
    static void save(MagnetiteWorld world, boolean flush) {
        HostCall.call(HostCall.WORLD_SETTINGS, world.rustId(), new Wire.Writer().i32(S_SAVE).i32(flush ? 1 : 0)
                .toBytes());
    }

    static void hardcore(MagnetiteWorld world, boolean on) {
        HostCall.call(HostCall.WORLD_SETTINGS, world.rustId(), new Wire.Writer().i32(S_HARDCORE).i32(on ? 1 : 0)
                .toBytes());
    }

    /** Returns block data as a saved block state with its name and properties. */
    static Map<String, Object> stateTag(BlockData data) {
        String text = data.getAsString();
        int open = text.indexOf('[');
        Map<String, Object> out = Nbt.compound();
        out.put("Name", open < 0 ? text : text.substring(0, open));
        if (open >= 0 && text.endsWith("]")) {
            Map<String, Object> props = Nbt.compound();
            for (String pair : text.substring(open + 1, text.length() - 1).split(",")) {
                int eq = pair.indexOf('=');
                if (eq > 0) {
                    props.put(pair.substring(0, eq), pair.substring(eq + 1));
                }
            }
            if (!props.isEmpty()) {
                out.put("Properties", props);
            }
        }
        return out;
    }

    /** Returns the level event data of an effect, like CraftEffect getDataValue. */
    static int effectData(Effect effect, @Nullable Object data) {
        if (data == null) {
            return effect == Effect.ELECTRIC_SPARK ? -1 : 0;
        }
        if (data instanceof Integer i) {
            return i;
        }
        if (data instanceof Boolean b) {
            return b ? 1 : 0;
        }
        if (data instanceof Color c) {
            return c.asRGB() & 0xFFFFFF;
        }
        if (data instanceof BlockFace f) {
            int i = face(f);
            if (i < 0 || i > 5) {
                throw new IllegalArgumentException("Bad face " + f + " for " + effect);
            }
            return i;
        }
        if (data instanceof Axis a) {
            return a.ordinal();
        }
        if (data instanceof BlockData b) {
            return StateBlockData.stateOf(b);
        }
        if (data instanceof Material m && m.isBlock() && effect != Effect.RECORD_PLAY) {
            return StateBlockData.stateOf(m.createBlockData());
        }
        return 0;
    }

    /** Returns the jukebox song a record effect plays, empty for other effects. */
    static String effectSong(Effect effect, @Nullable Object data) {
        if (effect != Effect.RECORD_PLAY || data == null) {
            return "";
        }
        if (data instanceof JukeboxSong song) {
            return song.getKey().toString();
        }
        if (data instanceof Material m) {
            if (m == Material.AIR) {
                return "";
            }
            if (!m.isRecord()) {
                throw new IllegalArgumentException("Invalid record type for Material " + m);
            }
            // The vanilla discs play the song of their own name.
            return "minecraft:" + m.getKey().getKey().replace("music_disc_", "");
        }
        return "";
    }

    /** Reads pairs of chunk coordinates. */
    static List<int[]> pairs(Wire.Reader in) {
        int n = in.i32();
        List<int[]> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            out.add(new int[] {in.i32(), in.i32()});
        }
        return out;
    }
}
