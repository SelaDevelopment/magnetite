package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Bukkit;
import org.bukkit.Keyed;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.entity.AnimalTamer;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** Species, riding and projectile methods of mobs over HostCall.MOB_STATE, one property each. */
final class MobState {

    /** Returned when a method is not one of these. */
    static final Object SKIP = new Object();

    private static final int NONE = 0;
    private static final int LONG = 1;
    private static final int DOUBLE = 2;
    private static final int TEXT = 3;

    /** A species method body. */
    @FunctionalInterface
    interface Call {
        /** Answers the method, null for a void method. */
        @Nullable Object run(int id, Object self, Object[] a);
    }

    private record Entry(Class<?> on, int args, Call call) {
    }

    private static final Map<String, List<Entry>> CALLS = new HashMap<>();

    // Paper state that no save keeps, by entity id, like the Paper only fields of the mobs.
    private static final Map<Integer, Map<String, Object>> LOCAL = new ConcurrentHashMap<>();

    /** The projectile an event is about with its shooter. */
    private record Shot(int projectile, @Nullable Entity shooter) {
    }

    private static final ThreadLocal<@Nullable Shot> SHOT = new ThreadLocal<>();

    static {
        SpeciesCommon.register();
        SpeciesAnimals.register();
        SpeciesMonsters.register();
        SpeciesVillagers.register();
    }

    private MobState() {
    }

    /** Registers a method of an interface for any argument count. */
    static void on(Class<?> on, String name, Call call) {
        on(on, name, -1, call);
    }

    /** Registers a method of an interface with a given argument count, minus one for any. */
    static void on(Class<?> on, String name, int args, Call call) {
        CALLS.computeIfAbsent(name, k -> new ArrayList<>()).add(new Entry(on, args, call));
    }

    /** Registers a boolean property. */
    static void bool(Class<?> on, String getter, @Nullable String setter, String key) {
        on(on, getter, 0, (id, s, a) -> flag(id, key));
        if (setter != null) {
            on(on, setter, 1, (id, s, a) -> put(id, key, a[0]));
        }
    }

    /** Registers a number property with a fallback for when Rust has none. */
    static void integer(Class<?> on, String getter, @Nullable String setter, String key, long fallback) {
        on(on, getter, 0, (id, s, a) -> num(id, key, fallback));
        if (setter != null) {
            on(on, setter, 1, (id, s, a) -> put(id, key, a[0]));
        }
    }

    /** Registers a block position property seen as a location in the world of the entity. */
    static void place(Class<?> on, String getter, @Nullable String setter, String key) {
        on(on, getter, 0, (id, s, a) -> location(id, s, key));
        if (setter != null) {
            on(on, setter, 1, (id, s, a) -> put(id, key, blockText((Location) a[0])));
        }
    }

    /** Registers an enum property whose Rust form is the lower case vanilla name. */
    static <E extends Enum<E>> void named(Class<?> on, String getter, @Nullable String setter, String key,
            Class<E> type) {
        E[] values = type.getEnumConstants();
        on(on, getter, 0, (id, s, a) -> {
            String t = text(id, key);
            String name = t.substring(t.indexOf(':') + 1);
            for (E e : values) {
                if (e.name().toLowerCase(Locale.ROOT).equals(name)) {
                    return e;
                }
            }
            return values[0];
        });
        if (setter != null) {
            on(on, setter, 1, (id, s, a) -> {
                if (a[0] == null) {
                    throw new IllegalArgumentException(type.getSimpleName() + " cannot be null");
                }
                return put(id, key, ((Enum<?>) a[0]).name().toLowerCase(Locale.ROOT));
            });
        }
    }

    /** Registers an enum property whose Rust form is the number in constant order. */
    static <E extends Enum<E>> void ordinal(Class<?> on, String getter, @Nullable String setter, String key,
            Class<E> type) {
        E[] values = type.getEnumConstants();
        on(on, getter, 0, (id, s, a) -> values[(int) Math.max(0, Math.min(values.length - 1, num(id, key, 0)))]);
        if (setter != null) {
            on(on, setter, 1, (id, s, a) -> {
                if (a[0] == null) {
                    throw new IllegalArgumentException(type.getSimpleName() + " cannot be null");
                }
                return put(id, key, ((Enum<?>) a[0]).ordinal());
            });
        }
    }

    /** Registers a registry entry property whose Rust form is the entry key. */
    static <T extends Keyed> void keyed(Class<?> on, String getter, @Nullable String setter, String key,
            RegistryKey<T> registry) {
        on(on, getter, 0, (id, s, a) -> entry(registry, text(id, key)));
        if (setter != null) {
            on(on, setter, 1, (id, s, a) -> {
                if (a[0] == null) {
                    throw new IllegalArgumentException("Variant cannot be null");
                }
                return put(id, key, key(a[0]));
            });
        }
    }

    /** Looks up a registry entry by key text, or null. */
    static <T extends Keyed> @Nullable T entry(RegistryKey<T> registry, String key) {
        NamespacedKey k = NamespacedKey.fromString(key);
        return k == null ? null : RegistryAccess.registryAccess().getRegistry(registry).get(k);
    }

    /** Reads one property as a Long, Double or String, or null when the entity has none. */
    static @Nullable Object get(int id, String key) {
        HostCall.Result r = HostCall.call(HostCall.MOB_STATE, 0,
                new Wire.Writer().i32(id).text(key).i32(0).toBytes());
        if (!r.ok()) {
            return null;
        }
        return value(r.reader());
    }

    private static @Nullable Object value(Wire.Reader in) {
        return switch (in.i32()) {
            case LONG -> in.i64();
            case DOUBLE -> Double.longBitsToDouble(in.i64());
            case TEXT -> in.text();
            default -> null;
        };
    }

    private static Wire.Writer value(Wire.Writer w, @Nullable Object value) {
        if (value == null) {
            w.i32(NONE);
        } else if (value instanceof Boolean b) {
            w.i32(LONG).i64(b ? 1 : 0);
        } else if (value instanceof Double || value instanceof Float) {
            w.i32(DOUBLE).i64(Double.doubleToLongBits(((Number) value).doubleValue()));
        } else if (value instanceof Number n) {
            w.i32(LONG).i64(n.longValue());
        } else {
            w.i32(TEXT).text(value.toString());
        }
        return w;
    }

    /** Writes one property and returns true when the entity took it. */
    static boolean set(int id, String key, @Nullable Object value) {
        Wire.Writer w = value(new Wire.Writer().i32(id).text(key).i32(1), value);
        return HostCall.call(HostCall.MOB_STATE, 0, w.toBytes()).ok();
    }

    /** Runs an entity action in the main window through HostCall.MOB_ACTION, null when it failed. */
    static @Nullable Object act(int id, String action, @Nullable Object arg) {
        Wire.Writer w = value(new Wire.Writer().i32(id).text(action), arg);
        HostCall.Result r = HostCall.call(HostCall.MOB_ACTION, 0, w.toBytes());
        return r.ok() ? value(r.reader()) : null;
    }

    /** Reads a number property. */
    static long num(int id, String key, long fallback) {
        return get(id, key) instanceof Number n ? n.longValue() : fallback;
    }

    /** Shooter of a projectile, from the running event while Rust may not read the projectile. */
    static @Nullable Entity shooter(int id) {
        if (get(id, "shooter") instanceof Number n) {
            return entity(n.longValue());
        }
        Shot shot = SHOT.get();
        return shot != null && shot.projectile() == id ? shot.shooter() : null;
    }

    /** Runs an event about a projectile whose shooter is known. */
    static void duringShot(int projectile, @Nullable Entity shooter, Runnable event) {
        Shot before = SHOT.get();
        SHOT.set(new Shot(projectile, shooter));
        try {
            event.run();
        } finally {
            if (before == null) {
                SHOT.remove();
            } else {
                SHOT.set(before);
            }
        }
    }

    /** Reads a decimal property. */
    static double real(int id, String key, double fallback) {
        return get(id, key) instanceof Number n ? n.doubleValue() : fallback;
    }

    /** Reads a boolean property, false when Rust has none. */
    static boolean flag(int id, String key) {
        return num(id, key, 0) != 0;
    }

    /** Reads a text property, empty when Rust has none. */
    static String text(int id, String key) {
        return get(id, key) instanceof String s ? s : "";
    }

    /** Writes a property for a void setter. */
    static @Nullable Object put(int id, String key, @Nullable Object value) {
        set(id, key, value);
        return null;
    }

    /** Reads Paper state that no save keeps. */
    static Object local(int id, String key, Object fallback) {
        Map<String, Object> m = LOCAL.get(id);
        Object v = m == null ? null : m.get(key);
        return v == null ? fallback : v;
    }

    /** Sets Paper state that no save keeps, null to forget it. */
    static @Nullable Object putLocal(int id, String key, @Nullable Object value) {
        if (value == null) {
            Map<String, Object> m = LOCAL.get(id);
            if (m != null) {
                m.remove(key);
            }
        } else {
            LOCAL.computeIfAbsent(id, k -> new ConcurrentHashMap<>()).put(key, value);
        }
        return null;
    }

    /** Finds a live entity by id, players included. */
    static @Nullable Entity entity(long id) {
        if (id < 0) {
            return null;
        }
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (p.getEntityId() == id) {
                return p;
            }
        }
        return MagnetiteMob.byId((int) id);
    }

    /** Parses a uuid text, null for empty. */
    static @Nullable UUID uuid(String s) {
        return s.isEmpty() ? null : UUID.fromString(s);
    }

    /** The player of a uuid, online or not. */
    static @Nullable AnimalTamer tamer(@Nullable UUID uuid) {
        if (uuid == null) {
            return null;
        }
        Player online = Bukkit.getPlayer(uuid);
        return online != null ? online : Bukkit.getOfflinePlayer(uuid);
    }

    /** The key text of a keyed value, or null. */
    static @Nullable String key(@Nullable Object keyed) {
        return keyed instanceof Keyed k ? k.getKey().toString() : null;
    }

    /** A block position property as a location in the world of the entity, or null. */
    static @Nullable Location location(int id, Object self, String key) {
        int[] p = block(text(id, key));
        return p == null ? null : new Location(((Entity) self).getWorld(), p[0], p[1], p[2]);
    }

    /** Parses x,y,z, or null when the text is not one. */
    static int @Nullable [] block(String s) {
        String[] parts = s.split(",");
        if (parts.length < 3) {
            return null;
        }
        return new int[] {Integer.parseInt(parts[0].trim()), Integer.parseInt(parts[1].trim()),
            Integer.parseInt(parts[2].trim())};
    }

    /** The block position text of a location, empty for null. */
    static String blockText(@Nullable Location at) {
        return at == null ? "" : at.getBlockX() + "," + at.getBlockY() + "," + at.getBlockZ();
    }

    private static Object cast(@Nullable Object v, Class<?> type) {
        if (v instanceof Number n) {
            if (type == int.class || type == Integer.class) {
                return n.intValue();
            }
            if (type == float.class || type == Float.class) {
                return n.floatValue();
            }
            if (type == double.class || type == Double.class) {
                return n.doubleValue();
            }
            if (type == long.class || type == Long.class) {
                return n.longValue();
            }
        }
        return v;
    }

    /** Answers a species, riding or projectile method, or SKIP when it is none of these. */
    static @Nullable Object invoke(int id, Object proxy, Method m, Object[] a) {
        if (id < 0) {
            return SKIP;
        }
        List<Entry> list = CALLS.get(m.getName());
        if (list == null) {
            return SKIP;
        }
        for (Entry e : list) {
            if ((e.args() < 0 || e.args() == a.length) && e.on().isInstance(proxy)) {
                return cast(e.call().run(id, proxy, a), m.getReturnType());
            }
        }
        return SKIP;
    }
}
