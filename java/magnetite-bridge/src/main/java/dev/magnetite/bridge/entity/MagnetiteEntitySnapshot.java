package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.registry.Unimplemented;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** The saved data of an entity with passengers but no uuids, so a copy gets fresh uuids. */
public final class MagnetiteEntitySnapshot implements EntitySnapshot {

    private static final Pattern PLAIN_KEY = Pattern.compile("[A-Za-z0-9._+-]+");

    private final EntityType type;
    private final String typeKey;
    private final Map<String, Object> data;

    private MagnetiteEntitySnapshot(EntityType type, String typeKey, Map<String, Object> data) {
        this.type = type;
        this.typeKey = typeKey;
        this.data = data;
    }

    /** Saves a live entity, where players and passengers have no data of their own. */
    static @Nullable EntitySnapshot of(int entityId, EntityType type) {
        HostCall.Result r = HostCall.call(HostCall.MOB_DATA, 0, new Wire.Writer().i32(entityId).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        Map<String, Object> data = Nbt.decodeCompound(in.bytes());
        forget(data);
        return new MagnetiteEntitySnapshot(type, kind, data);
    }

    /** Wraps saved entity data that names its type, such as a spawner entity. */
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

    /** Returns a copy of the saved data with the type id first, as a spawner entry holds it. */
    public Map<String, Object> toTag() {
        Map<String, Object> out = Nbt.compound();
        out.put("id", typeKey);
        out.putAll(Nbt.decodeCompound(Nbt.encode(data)));
        return out;
    }

    // Drops the uuids of the entity and every passenger, so copies get their own.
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
        throw Unimplemented.of("EntitySnapshot.createEntity without a location");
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
        StringBuilder out = new StringBuilder("{id:");
        quote(out, typeKey);
        for (Map.Entry<String, Object> e : data.entrySet()) {
            out.append(',');
            key(out, e.getKey());
            out.append(':');
            snbt(out, e.getValue());
        }
        return out.append('}').toString();
    }

    // Writes a value in the vanilla SNBT form.
    private static void snbt(StringBuilder out, Object v) {
        switch (v) {
            case Boolean b -> out.append(b ? "1b" : "0b");
            case Byte b -> out.append(b).append('b');
            case Short s -> out.append(s).append('s');
            case Integer i -> out.append(i);
            case Long l -> out.append(l).append('L');
            case Float f -> out.append(f).append('f');
            case Double d -> out.append(d).append('d');
            case String s -> quote(out, s);
            case byte[] a -> {
                out.append("[B;");
                for (int i = 0; i < a.length; i++) {
                    out.append(i == 0 ? "" : ",").append(a[i]).append('B');
                }
                out.append(']');
            }
            case int[] a -> {
                out.append("[I;");
                for (int i = 0; i < a.length; i++) {
                    out.append(i == 0 ? "" : ",").append(a[i]);
                }
                out.append(']');
            }
            case long[] a -> {
                out.append("[L;");
                for (int i = 0; i < a.length; i++) {
                    out.append(i == 0 ? "" : ",").append(a[i]).append('L');
                }
                out.append(']');
            }
            case List<?> list -> {
                out.append('[');
                for (int i = 0; i < list.size(); i++) {
                    if (i > 0) {
                        out.append(',');
                    }
                    snbt(out, list.get(i));
                }
                out.append(']');
            }
            case Map<?, ?> map -> {
                out.append('{');
                boolean first = true;
                for (Map.Entry<?, ?> e : map.entrySet()) {
                    if (!first) {
                        out.append(',');
                    }
                    first = false;
                    key(out, String.valueOf(e.getKey()));
                    out.append(':');
                    snbt(out, e.getValue());
                }
                out.append('}');
            }
            default -> throw new IllegalArgumentException("Not an NBT value " + v);
        }
    }

    private static void key(StringBuilder out, String key) {
        if (PLAIN_KEY.matcher(key).matches()) {
            out.append(key);
        } else {
            quote(out, key);
        }
    }

    private static void quote(StringBuilder out, String s) {
        out.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') {
                out.append('\\');
            }
            out.append(c);
        }
        out.append('"');
    }
}
