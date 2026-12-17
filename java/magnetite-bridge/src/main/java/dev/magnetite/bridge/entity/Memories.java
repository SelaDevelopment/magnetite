package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.entity.memory.MemoryKey;
import org.jspecify.annotations.Nullable;

/** The brain memories of a mob. */
final class Memories {

    private Memories() {
    }

    private static String property(MemoryKey<?> key) {
        return "memory:" + key.getKey().getKey();
    }

    /** Reads a memory and returns null when the mob has none. */
    static @Nullable Object get(int id, MemoryKey<?> key) {
        Object value = MobState.get(id, property(key));
        Class<?> type = key.getMemoryClass();
        if (value instanceof Number n) {
            return type == Boolean.class ? (Object) (n.longValue() != 0)
                    : type == Integer.class ? (Object) n.intValue() : (Object) n.longValue();
        }
        if (value instanceof String s && type == UUID.class) {
            return UUID.fromString(s);
        }
        if (!(value instanceof String s) || type != Location.class) {
            return null;
        }
        String[] p = s.split(",");
        return new Location(MagnetiteWorld.byRustId(Integer.parseInt(p[0])), Integer.parseInt(p[1]),
                Integer.parseInt(p[2]), Integer.parseInt(p[3]));
    }

    /** Writes a memory the mob can have. */
    static void set(int id, MemoryKey<?> key, @Nullable Object value) {
        Object plain = value;
        if (value instanceof Location at) {
            plain = ((MagnetiteWorld) at.getWorld()).rustId() + "," + at.getBlockX() + "," + at.getBlockY() + ","
                    + at.getBlockZ();
        } else if (value instanceof UUID uuid) {
            plain = uuid.toString();
        } else if (value != null && !(value instanceof Number || value instanceof Boolean)) {
            throw new UnsupportedOperationException("Do not know how to map " + value);
        }
        MobState.set(id, property(key), plain);
    }
}
