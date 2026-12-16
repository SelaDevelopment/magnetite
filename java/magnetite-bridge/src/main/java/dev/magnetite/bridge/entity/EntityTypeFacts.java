package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.nbt.Nbt;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.NamespacedKey;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.SpawnCategory;
import org.jspecify.annotations.Nullable;

/** What the host knows about an entity type. */
public final class EntityTypeFacts {

    private static final int ENTITY_TYPE = 12;
    private static final Map<NamespacedKey, EntityTypeFacts> CACHE = new ConcurrentHashMap<>();
    private static final Map<EntityType, byte[]> SAVED = new ConcurrentHashMap<>();

    /** The base and the final value of one default attribute. */
    public record Attribute(double base, double value) {
    }

    private final String category;
    private final boolean living;
    private final Map<String, Attribute> attributes;

    private EntityTypeFacts(String category, boolean living, Map<String, Attribute> attributes) {
        this.category = category;
        this.living = living;
        this.attributes = attributes;
    }

    /** Reads the facts of a type. */
    public static @Nullable EntityTypeFacts of(NamespacedKey key) {
        EntityTypeFacts known = CACHE.get(key);
        if (known != null) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(ENTITY_TYPE).text(key.toString()).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        String category = in.text();
        boolean living = in.i32() != 0;
        int n = in.i32();
        Map<String, Attribute> attributes = new LinkedHashMap<>();
        for (int i = 0; i < n; i++) {
            String name = in.text();
            attributes.put(name, new Attribute(EntityState.dbl(in), EntityState.dbl(in)));
        }
        EntityTypeFacts facts = new EntityTypeFacts(category, living, Map.copyOf(attributes));
        CACHE.put(key, facts);
        return facts;
    }

    /** A copy of the data that a new entity of a type saves. */
    public static Map<String, Object> saved(EntityType type) {
        byte[] known = SAVED.get(type);
        if (known == null) {
            String text = TypeFacts.of(type).text("saved", "");
            if (text.isEmpty()) {
                return Nbt.compound();
            }
            known = Nbt.encode(ItemOps.parseSnbt(text));
            SAVED.put(type, known);
        }
        return Nbt.decodeCompound(known);
    }

    /** Tells whether the type is a living entity with default attributes. */
    public boolean living() {
        return living;
    }

    /** The default attributes by their key. */
    public Map<String, Attribute> attributes() {
        return attributes;
    }

    /** The spawn category the host lists the type under. */
    public SpawnCategory spawnCategory() {
        return EntityApi.spawnCategory(category);
    }
}
