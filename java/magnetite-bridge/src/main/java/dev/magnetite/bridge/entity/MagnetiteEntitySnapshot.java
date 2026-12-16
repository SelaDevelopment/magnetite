package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.generator.GenEntity;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.nbt.Snbt;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** The saved data of an entity with passengers but no uuids. */
public final class MagnetiteEntitySnapshot implements EntitySnapshot {

    private final EntityType type;
    private final String typeKey;
    private final Map<String, Object> data;

    private MagnetiteEntitySnapshot(EntityType type, String typeKey, Map<String, Object> data) {
        this.type = type;
        this.typeKey = typeKey;
        this.data = data;
    }

    /** Saves a live entity. */
    static @Nullable EntitySnapshot of(int entityId, EntityType type) {
        HostCall.Result r = HostCall.call(HostCall.MOB_DATA, 0, new Wire.Writer().i32(entityId).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        Map<String, Object> data = Nbt.decodeCompound(in.bytes());
        forget(data);
        data.remove("Pos");
        return new MagnetiteEntitySnapshot(type, kind, data);
    }

    /** Returns the data of any live entity as text. */
    static @Nullable String text(int entityId, EntityType type) {
        HostCall.Result r = HostCall.call(HostCall.MOB_DATA, 0, new Wire.Writer().i32(entityId).i32(1).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        Map<String, Object> data = Nbt.decodeCompound(in.bytes());
        forget(data);
        data.remove("Pos");
        return new MagnetiteEntitySnapshot(type, kind, data).getAsString();
    }

    /** Wraps saved entity data that names its type. */
    public static @Nullable MagnetiteEntitySnapshot fromTag(Map<String, Object> tag) {
        if (!(tag.get("id") instanceof String id)) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(id);
        EntityType type = key == null ? null : Registry.ENTITY_TYPE.get(key);
        if (type == null) {
            return null;
        }
        Map<String, Object> data = Nbt.decodeCompound(Nbt.encode(tag));
        data.remove("id");
        return new MagnetiteEntitySnapshot(type, key.toString(), data);
    }

    /** Returns a copy of the saved data with the type id first. */
    public Map<String, Object> toTag() {
        Map<String, Object> out = Nbt.compound();
        out.put("id", typeKey);
        out.putAll(Nbt.decodeCompound(Nbt.encode(data)));
        return out;
    }

    // Drops the uuids of the entity and every passenger.
    @SuppressWarnings("unchecked")
    private static void forget(Map<String, Object> tag) {
        tag.remove("UUID");
        if (tag.get("Passengers") instanceof List<?> riders) {
            for (Object rider : riders) {
                if (rider instanceof Map<?, ?> m) {
                    forget((Map<String, Object>) m);
                }
            }
        }
    }

    @Override
    public Entity createEntity(World world) {
        Map<String, Object> tag = toTag();
        tag.put("UUID", Nbt.uuid(UUID.randomUUID()));
        Entity entity = GenEntity.unspawned(world, tag);
        if (entity == null) {
            throw new IllegalArgumentException("Could not create an entity from the snapshot of " + typeKey);
        }
        return entity;
    }

    @Override
    public Entity createEntity(Location to) {
        Preconditions.checkArgument(to.getWorld() != null, "Location has no world");
        Entity entity = MagnetiteMob.spawn(to, typeKey, Nbt.encode(data));
        if (entity == null) {
            throw new IllegalArgumentException("Could not create an entity from the snapshot of " + typeKey);
        }
        return entity;
    }

    @Override
    public EntityType getEntityType() {
        return type;
    }

    @Override
    public String getAsString() {
        return Snbt.compact(toTag());
    }
}
