package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.NamespacedKey;
import org.bukkit.Tag;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** A vanilla entity type tag from the Rust tag snapshot. Read only and thread safe. */
public final class EntityTypeTag implements Tag<EntityType> {

    private static final String REGISTRY = "minecraft:entity_type";
    private static final Object LOCK = new Object();
    private static volatile @Nullable Map<NamespacedKey, EntityTypeTag> loaded;

    private final NamespacedKey key;
    private final Set<EntityType> values;

    private EntityTypeTag(NamespacedKey key, Set<EntityType> values) {
        this.key = key;
        this.values = Collections.unmodifiableSet(values);
    }

    /** Reads the tags again at the next use. */
    static void forget() {
        loaded = null;
    }

    // Every entity type tag by key.
    private static Map<NamespacedKey, EntityTypeTag> tags() {
        Map<NamespacedKey, EntityTypeTag> out = loaded;
        if (out != null) {
            return out;
        }
        synchronized (LOCK) {
            out = loaded;
            if (out == null) {
                out = load();
                // Snapshots that are not there yet are asked for again later.
                loaded = out;
            }
            return out == null ? Map.of() : out;
        }
    }

    private static @Nullable Map<NamespacedKey, EntityTypeTag> load() {
        byte[] names;
        byte[] tags;
        try {
            names = Native.registrySnapshot(REGISTRY);
            tags = Native.tagSnapshot(REGISTRY);
        } catch (RuntimeException | LinkageError e) {
            // No native table means no tags.
            return null;
        }
        if (names == null || tags == null) {
            return null;
        }
        Map<NamespacedKey, EntityType> byKey = new HashMap<>();
        for (EntityType type : EntityType.values()) {
            if (type != EntityType.UNKNOWN) {
                byKey.put(type.getKey(), type);
            }
        }
        List<@Nullable EntityType> byId = new ArrayList<>();
        Wire.Reader r = new Wire.Reader(names);
        while (r.hasMore()) {
            NamespacedKey k = NamespacedKey.fromString(r.text());
            int facts = r.i32();
            for (int i = 0; i < facts; i++) {
                r.i32();
            }
            byId.add(k == null ? null : byKey.get(k));
        }
        Map<NamespacedKey, EntityTypeTag> out = new LinkedHashMap<>();
        Wire.Reader t = new Wire.Reader(tags);
        while (t.hasMore()) {
            NamespacedKey tag = NamespacedKey.fromString(t.text());
            int count = t.i32();
            Set<EntityType> members = EnumSet.noneOf(EntityType.class);
            for (int i = 0; i < count; i++) {
                int id = t.i32();
                EntityType type = id >= 0 && id < byId.size() ? byId.get(id) : null;
                if (type != null) {
                    members.add(type);
                }
            }
            if (tag != null) {
                out.put(tag, new EntityTypeTag(tag, members));
            }
        }
        return Collections.unmodifiableMap(out);
    }

    /** Finds an entity type tag. */
    public static @Nullable EntityTypeTag find(NamespacedKey key) {
        return tags().get(key);
    }

    /** Returns every entity type tag. */
    public static List<EntityTypeTag> all() {
        return new ArrayList<>(tags().values());
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean isTagged(EntityType item) {
        return values.contains(item);
    }

    @Override
    public Set<EntityType> getValues() {
        return values;
    }

    @Override
    public boolean equals(Object obj) {
        return obj instanceof EntityTypeTag other && other.key.equals(key) && other.values.equals(values);
    }

    @Override
    public int hashCode() {
        return key.hashCode();
    }

    @Override
    public String toString() {
        return "Tag[" + key + "]";
    }
}
