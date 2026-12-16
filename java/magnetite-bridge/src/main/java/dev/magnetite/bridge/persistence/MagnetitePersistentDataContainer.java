package dev.magnetite.bridge.persistence;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import java.io.IOException;
import java.lang.reflect.Array;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import net.kyori.adventure.key.Key;
import org.bukkit.NamespacedKey;
import org.bukkit.persistence.PersistentDataAdapterContext;
import org.bukkit.persistence.PersistentDataContainer;
import org.bukkit.persistence.PersistentDataType;
import org.jspecify.annotations.Nullable;

/** Persistent data held in Java. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetitePersistentDataContainer implements PersistentDataContainer, PersistentDataAdapterContext {

    private static final List<PersistentDataType<?, ?>> PRIMITIVES = List.of(PersistentDataType.BYTE,
            PersistentDataType.SHORT, PersistentDataType.INTEGER, PersistentDataType.LONG, PersistentDataType.FLOAT,
            PersistentDataType.DOUBLE, PersistentDataType.STRING, PersistentDataType.BYTE_ARRAY,
            PersistentDataType.INTEGER_ARRAY, PersistentDataType.LONG_ARRAY, PersistentDataType.TAG_CONTAINER,
            PersistentDataType.TAG_CONTAINER_ARRAY);

    private final Map<NamespacedKey, Object> values = new LinkedHashMap<>();
    private final Map<NamespacedKey, PersistentDataType<?, ?>> types = new HashMap<>();
    private volatile @Nullable Runnable listener;

    /** Creates an empty container. */
    public MagnetitePersistentDataContainer() {
    }

    /** Runs an action after every change. */
    public void onChange(Runnable action) {
        listener = action;
    }

    private void changed() {
        Runnable action = listener;
        if (action != null) {
            action.run();
        }
    }

    @Override
    public synchronized <P, C> void set(NamespacedKey key, PersistentDataType<P, C> type, C value) {
        values.put(key, copy(type.toPrimitive(value, this)));
        types.put(key, primitiveOf(type));
        changed();
    }

    @Override
    public synchronized void remove(NamespacedKey key) {
        if (values.remove(key) != null) {
            types.remove(key);
            changed();
        }
    }

    @Override
    public synchronized <P, C> boolean has(NamespacedKey key, PersistentDataType<P, C> type) {
        Object value = values.get(key);
        return value != null && type.getPrimitiveType().isInstance(coerce(value, type.getPrimitiveType()));
    }

    // The name Minecraft gives the tag of a value.
    private static String tagName(Object value) {
        return switch (value) {
            case Integer i -> "IntTag";
            case byte[] b -> "ByteArrayTag";
            case int[] i -> "IntArrayTag";
            case long[] l -> "LongArrayTag";
            case PersistentDataContainer c -> "CompoundTag";
            case List<?> l -> "ListTag";
            case PersistentDataContainer[] c -> "ListTag";
            default -> value.getClass().getSimpleName() + "Tag";
        };
    }

    // Lists of containers read from NBT are arrays.
    private static Object coerce(Object value, Class<?> primitive) {
        if (primitive == List.class && value instanceof PersistentDataContainer[] array) {
            return new ArrayList<>(List.of(array));
        }
        if (primitive == PersistentDataContainer[].class && value instanceof List<?> list
                && list.stream().allMatch(PersistentDataContainer.class::isInstance)) {
            return list.toArray(new PersistentDataContainer[0]);
        }
        return value;
    }

    @Override
    public synchronized boolean has(NamespacedKey key) {
        return values.containsKey(key);
    }

    @Override
    public synchronized <P, C> @Nullable C get(NamespacedKey key, PersistentDataType<P, C> type) {
        Object value = values.get(key);
        if (value != null) {
            value = coerce(value, type.getPrimitiveType());
        }
        if (value == null) {
            return null;
        }
        Preconditions.checkArgument(type.getPrimitiveType().isInstance(value),
                "The found tag instance (%s) cannot store %s", tagName(value), type.getPrimitiveType().getSimpleName());
        return type.fromPrimitive(type.getPrimitiveType().cast(copy(value)), this);
    }

    @Override
    public <P, C> C getOrDefault(NamespacedKey key, PersistentDataType<P, C> type, C defaultValue) {
        C value = get(key, type);
        return value != null ? value : defaultValue;
    }

    @Override
    public synchronized @Nullable PersistentDataType<?, ?> getPrimitiveStorageType(Key key) {
        return types.get(new NamespacedKey(key.namespace(), key.value()));
    }

    @Override
    public synchronized Set<NamespacedKey> getKeys() {
        return new LinkedHashSet<>(values.keySet());
    }

    @Override
    public synchronized boolean isEmpty() {
        return values.isEmpty();
    }

    @Override
    public synchronized int getSize() {
        return values.size();
    }

    @Override
    public void copyTo(PersistentDataContainer other, boolean replace) {
        if (!(other instanceof MagnetitePersistentDataContainer target)) {
            throw new IllegalArgumentException("Can only copy to another Magnetite container");
        }
        Map<NamespacedKey, Object> mine;
        Map<NamespacedKey, PersistentDataType<?, ?>> myTypes;
        synchronized (this) {
            mine = new LinkedHashMap<>(values);
            myTypes = new HashMap<>(types);
        }
        synchronized (target) {
            for (Map.Entry<NamespacedKey, Object> entry : mine.entrySet()) {
                if (replace || !target.values.containsKey(entry.getKey())) {
                    target.values.put(entry.getKey(), copy(entry.getValue()));
                    target.types.put(entry.getKey(), myTypes.get(entry.getKey()));
                }
            }
            if (!mine.isEmpty()) {
                target.changed();
            }
        }
    }

    @Override
    public PersistentDataAdapterContext getAdapterContext() {
        return this;
    }

    @Override
    public PersistentDataContainer newPersistentDataContainer() {
        return new MagnetitePersistentDataContainer();
    }

    @Override
    public byte[] serializeToBytes() {
        return Nbt.encodeFile(toNbt());
    }

    @Override
    public void readFromBytes(byte[] bytes, boolean clear) throws IOException {
        MagnetitePersistentDataContainer read;
        try {
            read = fromNbt(Nbt.decodeFile(bytes));
        } catch (RuntimeException e) {
            throw new IOException("The bytes hold no persistent data", e);
        }
        if (clear) {
            copyFrom(read);
        } else {
            read.copyTo(this, true);
        }
    }

    private static PersistentDataType<?, ?> primitiveOf(PersistentDataType<?, ?> type) {
        Class<?> primitive = type.getPrimitiveType();
        for (PersistentDataType<?, ?> known : PRIMITIVES) {
            if (known.getPrimitiveType() == primitive) {
                return known;
            }
        }
        return type;
    }

    // Arrays and nested containers are copied so callers cannot change stored values.
    private static Object copy(Object value) {
        if (value.getClass().isArray()) {
            int length = Array.getLength(value);
            Object out = Array.newInstance(value.getClass().getComponentType(), length);
            System.arraycopy(value, 0, out, 0, length);
            return out;
        }
        if (value instanceof MagnetitePersistentDataContainer nested) {
            MagnetitePersistentDataContainer out = new MagnetitePersistentDataContainer();
            nested.copyTo(out, true);
            return out;
        }
        return value;
    }

    /** Copies every entry into a new container. */
    public MagnetitePersistentDataContainer copy() {
        MagnetitePersistentDataContainer out = new MagnetitePersistentDataContainer();
        copyTo(out, true);
        return out;
    }

    private synchronized Map<NamespacedKey, Object> snapshot() {
        return new LinkedHashMap<>(values);
    }

    /** Replaces the entries with those of another container. */
    public void copyFrom(MagnetitePersistentDataContainer other) {
        synchronized (this) {
            values.clear();
            types.clear();
            if (other.isEmpty()) {
                changed();
            }
        }
        other.copyTo(this, true);
    }

    /** Writes the entries in the Bukkit item layout. */
    public synchronized Map<String, Object> toNbt() {
        Map<String, Object> out = new LinkedHashMap<>();
        for (Map.Entry<NamespacedKey, Object> entry : values.entrySet()) {
            out.put(entry.getKey().toString(), nbtOf(entry.getValue()));
        }
        return out;
    }

    private static Object nbtOf(Object value) {
        if (value instanceof MagnetitePersistentDataContainer nested) {
            return nested.toNbt();
        }
        if (value instanceof PersistentDataContainer[] array) {
            List<Object> out = new ArrayList<>();
            for (PersistentDataContainer c : array) {
                out.add(c instanceof MagnetitePersistentDataContainer m ? m.toNbt() : new LinkedHashMap<>());
            }
            return out;
        }
        if (value instanceof Boolean b) {
            return (byte) (b ? 1 : 0);
        }
        if (value instanceof List<?> list) {
            List<Object> out = new ArrayList<>(list.size());
            for (Object element : list) {
                out.add(nbtOf(element));
            }
            return out;
        }
        return value;
    }

    /** Reads entries written by toNbt into a new container. */
    @SuppressWarnings("unchecked")
    public static MagnetitePersistentDataContainer fromNbt(Map<String, Object> nbt) {
        MagnetitePersistentDataContainer out = new MagnetitePersistentDataContainer();
        for (Map.Entry<String, Object> entry : nbt.entrySet()) {
            NamespacedKey key = NamespacedKey.fromString(entry.getKey());
            if (key == null) {
                continue;
            }
            Object value = entry.getValue();
            if (value instanceof Map<?, ?> m) {
                value = fromNbt((Map<String, Object>) m);
            } else if (value instanceof List<?> list && !list.isEmpty()
                    && list.stream().allMatch(Map.class::isInstance)) {
                PersistentDataContainer[] array = new PersistentDataContainer[list.size()];
                for (int i = 0; i < array.length; i++) {
                    array[i] = fromNbt((Map<String, Object>) list.get(i));
                }
                value = array;
            } else if (value instanceof List<?> list) {
                value = new ArrayList<>(list);
            }
            out.values.put(key, value);
            Object stored = value;
            for (PersistentDataType<?, ?> known : PRIMITIVES) {
                if (known.getPrimitiveType().isInstance(stored)) {
                    out.types.put(key, known);
                    break;
                }
            }
        }
        return out;
    }

    @Override
    public boolean equals(Object obj) {
        if (!(obj instanceof MagnetitePersistentDataContainer other)) {
            return false;
        }
        if (other == this) {
            return true;
        }
        Map<NamespacedKey, Object> mine = snapshot();
        Map<NamespacedKey, Object> theirs = other.snapshot();
        if (!mine.keySet().equals(theirs.keySet())) {
            return false;
        }
        for (Map.Entry<NamespacedKey, Object> entry : mine.entrySet()) {
            if (!Objects.deepEquals(entry.getValue(), theirs.get(entry.getKey()))) {
                return false;
            }
        }
        return true;
    }

    @Override
    public synchronized int hashCode() {
        return values.keySet().hashCode();
    }
}
