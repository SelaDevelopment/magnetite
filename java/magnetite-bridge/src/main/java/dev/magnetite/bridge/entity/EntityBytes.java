package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.generator.GenEntity;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.nbt.NbtFiles;
import dev.magnetite.bridge.world.StructureTemplates;
import io.papermc.paper.entity.EntitySerializationFlag;
import java.io.IOException;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;

/** Entities as gzip NBT bytes with id and data version, like the Paper unsafe serializeEntity. */
public final class EntityBytes {

    private static final int SERIALIZE = 0;

    private static final int PASSENGERS = 1;
    private static final int FORCE = 2;
    private static final int MISC = 4;
    private static final int PLAYER = 8;

    private EntityBytes() {
    }

    /** Serializes an entity, with its passengers when asked, stamped with the data version. */
    public static byte[] serialize(Entity entity, EntitySerializationFlag[] flags, int dataVersion) {
        Preconditions.checkNotNull(entity, "null cannot be serialized");
        Set<EntitySerializationFlag> set = Set.of(flags);
        boolean force = set.contains(EntitySerializationFlag.FORCE);
        Map<String, Object> unspawned = GenEntity.dataOf(entity);
        if (unspawned != null) {
            // An entity no world holds is not valid, so only the force flag lets it through.
            Preconditions.checkArgument(force, "Cannot serialize invalid or non-persistent entity %s(%s) without the FORCE flag",
                    entity.getType().getKey().getKey(), entity.getUniqueId());
            if (!set.contains(EntitySerializationFlag.PASSENGERS)) {
                unspawned.remove("Passengers");
            }
            return stamp(unspawned, dataVersion);
        }
        Preconditions.checkArgument(entity.getEntityId() >= 0, "Only CraftEntities can be serialized");
        int bits = (set.contains(EntitySerializationFlag.PASSENGERS) ? PASSENGERS : 0) | (force ? FORCE : 0)
                | (set.contains(EntitySerializationFlag.MISC) ? MISC : 0)
                | (set.contains(EntitySerializationFlag.PLAYER) ? PLAYER : 0);
        HostCall.Result r = StructureTemplates.onServerThread(HostCall.ENTITY_STATE, 0,
                new Wire.Writer().i32(SERIALIZE).i32(entity.getEntityId()).i32(bits).toBytes());
        if (r.code() == Abi.NOT_NOW) {
            throw new IllegalStateException("Entities can only be serialized on the server thread");
        }
        if (!r.ok()) {
            throw new IllegalArgumentException("Couldn't serialize entity");
        }
        Wire.Reader in = r.reader();
        int status = in.i32();
        String type = entity.getType().getKey().getKey();
        switch (status) {
            case 0 -> {
                return stamp(Nbt.decodeCompound(in.bytes()), dataVersion);
            }
            case 1 -> throw new IllegalArgumentException("Cannot serialize invalid or non-persistent entity " + type
                    + "(" + entity.getUniqueId() + ") without the FORCE flag");
            case 2 -> throw new IllegalArgumentException("Cannot serialize player(" + entity.getUniqueId()
                    + ") without the PLAYER flag");
            case 3 -> throw new IllegalArgumentException("Cannot serialize misc non-saveable entity " + type + "("
                    + entity.getUniqueId() + ") without the MISC flag");
            default -> throw new IllegalArgumentException("Couldn't serialize entity");
        }
    }

    private static byte[] stamp(Map<String, Object> tag, int dataVersion) {
        tag.put("DataVersion", dataVersion);
        return NbtFiles.compress(Nbt.encode(tag));
    }

    /** Makes an entity from serialized bytes, in no world until a plugin spawns it. */
    public static Entity deserialize(byte[] data, World world, boolean preserveUuid, boolean preservePassengers) {
        Preconditions.checkNotNull(data, "null cannot be deserialized");
        Preconditions.checkArgument(data.length > 0, "cannot deserialize nothing");
        Map<String, Object> tag;
        try {
            tag = Nbt.decodeCompound(NbtFiles.decompress(data));
        } catch (IOException e) {
            throw new RuntimeException(e);
        }
        tag.remove("DataVersion");
        if (!preservePassengers) {
            tag.remove("Passengers");
        }
        check(tag);
        if (!preserveUuid) {
            forget(tag);
        }
        Entity e = GenEntity.unspawned(world, tag);
        if (e == null) {
            throw new IllegalArgumentException("An ID was not found for the data. Did you downgrade?");
        }
        return e;
    }

    // Like EntityType create, every entity of the tree needs a type that can be made.
    private static void check(Map<String, Object> tag) {
        NamespacedKey key = tag.get("id") instanceof String s ? NamespacedKey.fromString(s) : null;
        EntityType type = key == null ? null : Registry.ENTITY_TYPE.get(key);
        if (type == null || type == EntityType.PLAYER || type == EntityType.UNKNOWN) {
            throw new IllegalArgumentException("An ID was not found for the data. Did you downgrade?");
        }
        if (tag.get("Passengers") instanceof List<?> riders) {
            for (Object rider : riders) {
                if (rider instanceof Map<?, ?> m) {
                    check(cast(m));
                }
            }
        }
    }

    // Drops the uuids of the entity and every passenger, so a copy gets its own.
    private static void forget(Map<String, Object> tag) {
        tag.remove("UUID");
        if (tag.get("Passengers") instanceof List<?> riders) {
            for (Object rider : riders) {
                if (rider instanceof Map<?, ?> m) {
                    forget(cast(m));
                }
            }
        }
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> cast(Map<?, ?> m) {
        return (Map<String, Object>) m;
    }
}
