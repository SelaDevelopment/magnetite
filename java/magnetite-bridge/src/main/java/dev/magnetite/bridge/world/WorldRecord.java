package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.WorldType;

/** One world as Rust describes it in the world list and world create host calls. */
public record WorldRecord(int id, String name, NamespacedKey key, World.Environment environment, boolean loaded,
        int minY, int height, int logicalHeight, int seaLevel, long seed, boolean structures, boolean hardcore,
        WorldType type, String folder, int flags, UUID uid) {

    /** The world has sky light. */
    public static final int FLAG_SKYLIGHT = 1;
    /** The world has a ceiling. */
    public static final int FLAG_CEILING = 2;
    /** Water evaporates. */
    public static final int FLAG_ULTRAWARM = 4;
    /** The world is natural. */
    public static final int FLAG_NATURAL = 8;
    /** Respawn anchors work. */
    public static final int FLAG_ANCHOR = 16;
    /** The time of day never moves. */
    public static final int FLAG_FIXED_TIME = 32;
    /** Piglins do not zombify. */
    public static final int FLAG_PIGLIN_SAFE = 64;
    /** Raids may start. */
    public static final int FLAG_RAIDS = 128;

    /** Returns whether any bit of the flag mask is set. */
    public boolean has(int flag) {
        return (flags & flag) != 0;
    }

    /** Reads one record. */
    public static WorldRecord read(Wire.Reader r) {
        int id = r.i32();
        String name = r.text();
        NamespacedKey key = NamespacedKey.fromString(r.text());
        World.Environment env = switch (r.i32()) {
            case 1 -> World.Environment.NETHER;
            case 2 -> World.Environment.THE_END;
            case 3 -> World.Environment.CUSTOM;
            default -> World.Environment.NORMAL;
        };
        boolean loaded = r.i32() != 0;
        int minY = r.i32();
        int height = r.i32();
        int logical = r.i32();
        int sea = r.i32();
        long seed = r.i64();
        boolean structures = r.i32() != 0;
        boolean hardcore = r.i32() != 0;
        WorldType type = WorldType.getByName(r.text());
        String folder = r.text();
        int flags = r.i32();
        UUID uid = new UUID(r.i64(), r.i64());
        return new WorldRecord(id, name, key != null ? key : NamespacedKey.minecraft("overworld"), env, loaded, minY,
                height, logical, sea, seed, structures, hardcore, type != null ? type : WorldType.NORMAL, folder,
                flags, uid);
    }

    /** Reads every record of a world list. */
    public static List<WorldRecord> readAll(byte[] bytes) {
        Wire.Reader r = new Wire.Reader(bytes);
        List<WorldRecord> out = new ArrayList<>();
        while (r.hasMore()) {
            out.add(read(r));
        }
        return out;
    }

    /** Returns the Rust environment code of a Bukkit environment. */
    public static int code(World.Environment env) {
        return switch (env) {
            case NETHER -> 1;
            case THE_END -> 2;
            case CUSTOM -> 3;
            default -> 0;
        };
    }
}
