package dev.magnetite.bridge.persistence;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.ObjectInputStream;
import java.io.ObjectOutputStream;
import java.io.Serializable;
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

    /** Runs an action after every change, for holders that save the data elsewhere. */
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

    // Lists of containers read from NBT are arrays, a list type asks for them as a list.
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
        if (value == null || !type.getPrimitiveType().isInstance(value)) {
            return null;
        }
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
    public synchronized byte[] serializeToBytes() throws IOException {
        Map<String, Serializable> plain = new LinkedHashMap<>();
        for (Map.Entry<NamespacedKey, Object> entry : values.entrySet()) {
            plain.put(entry.getKey().toString(), toSerializable(entry.getValue()));
        }
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        try (ObjectOutputStream out = new ObjectOutputStream(bytes)) {
            out.writeObject(plain);
        }
        return bytes.toByteArray();
    }

    @Override
    public synchronized void readFromBytes(byte[] bytes, boolean clear) throws IOException {
        if (clear) {
            values.clear();
            types.clear();
        }
        try (ObjectInputStream in = new ObjectInputStream(new ByteArrayInputStream(bytes))) {
            if (in.readObject() instanceof Map<?, ?> plain) {
                for (Map.Entry<?, ?> entry : plain.entrySet()) {
                    NamespacedKey key = NamespacedKey.fromString(String.valueOf(entry.getKey()));
                    if (key != null && entry.getValue() != null) {
                        values.put(key, fromSerializable(entry.getValue()));
                    }
                }
            }
        } catch (ClassNotFoundException e) {
            throw new IOException("Unknown value in persistent data bytes", e);
        }
        changed();
    }

    private static Serializable toSerializable(Object value) {
        if (value instanceof MagnetitePersistentDataContainer nested) {
            Map<String, Serializable> plain = new LinkedHashMap<>();
            for (Map.Entry<NamespacedKey, Object> entry : nested.snapshot().entrySet()) {
                plain.put(entry.getKey().toString(), toSerializable(entry.getValue()));
            }
            return new NestedMarker(plain);
        }
        if (value instanceof PersistentDataContainer[] array) {
            Serializable[] out = new Serializable[array.length];
            for (int i = 0; i < array.length; i++) {
                out[i] = toSerializable(array[i]);
            }
            return out;
        }
        if (value instanceof List<?> list) {
            ArrayList<Serializable> out = new ArrayList<>();
            for (Object element : list) {
                out.add(toSerializable(element));
            }
            return out;
        }
        if (value instanceof Serializable serializable) {
            return serializable;
        }
        throw new IllegalArgumentException("Cannot store " + value.getClass().getName());
    }

    private static Object fromSerializable(Object value) {
        if (value instanceof NestedMarker(Map<String, Serializable> plain)) {
            MagnetitePersistentDataContainer nested = new MagnetitePersistentDataContainer();
            for (Map.Entry<String, Serializable> entry : plain.entrySet()) {
                NamespacedKey key = NamespacedKey.fromString(entry.getKey());
                if (key != null) {
                    nested.values.put(key, fromSerializable(entry.getValue()));
                }
            }
            return nested;
        }
        return value;
    }

    /** Serialized form of a nested container. */
    private record NestedMarker(Map<String, Serializable> values) implements Serializable {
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

    /** Writes the entries in the Bukkit item layout, the namespaced key as the compound key. */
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
