package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.registry.GameData;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Block property tables from the Rust snapshot, in state id order, last varying fastest. */
public final class BlockStates {

    /** Snapshot name of the block properties. */
    static final String SNAPSHOT = "magnetite:block_properties";

    private static final Object LOCK = new Object();
    private static volatile @Nullable List<Info> all;

    private BlockStates() {
    }

    /** The properties of one block. */
    public static final class Info {
        private final int index;
        private final NamespacedKey key;
        private final String[] names;
        private final String[][] values;
        private final int[] strides;

        Info(int index, NamespacedKey key, String[] names, String[][] values) {
            this.index = index;
            this.key = key;
            this.names = names;
            this.values = values;
            this.strides = new int[names.length];
            int stride = 1;
            for (int i = names.length - 1; i >= 0; i--) {
                strides[i] = stride;
                stride *= values[i].length;
            }
        }

        /** Returns the block key. */
        public NamespacedKey key() {
            return key;
        }

        /** Returns the material of the block, AIR when it has none. */
        public Material material() {
            Material m = GameData.material(key);
            return m != null ? m : Material.AIR;
        }

        /** Returns the number of properties. */
        public int count() {
            return names.length;
        }

        /** Returns the name of a property. */
        public String name(int property) {
            return names[property];
        }

        /** Returns the values of a property in state id order. */
        public String[] values(int property) {
            return values[property];
        }

        /** Finds a property position by name, or minus one. */
        public int property(String name) {
            for (int i = 0; i < names.length; i++) {
                if (names[i].equals(name)) {
                    return i;
                }
            }
            return -1;
        }

        /** Returns the first state id of the block. */
        public int firstState() {
            return GameData.get().blockFact(index, 0);
        }

        /** Returns the default state id of the block. */
        public int defaultState() {
            return GameData.get().blockFact(index, 2);
        }

        /** Reads the value position of a property in a state. */
        int valueIndex(int state, int property) {
            return ((state - firstState()) / strides[property]) % values[property].length;
        }

        /** Returns the state with one property changed. */
        int with(int state, int property, int value) {
            int current = valueIndex(state, property);
            return state + (value - current) * strides[property];
        }
    }

    private static List<Info> table() {
        List<Info> known = all;
        if (known != null) {
            return known;
        }
        synchronized (LOCK) {
            known = all;
            if (known == null) {
                known = load();
                all = known;
            }
            return known;
        }
    }

    private static List<Info> load() {
        List<Info> out = new ArrayList<>();
        byte[] snapshot;
        try {
            snapshot = Native.registrySnapshot(SNAPSHOT);
        } catch (RuntimeException | LinkageError e) {
            return out;
        }
        if (snapshot == null) {
            return out;
        }
        Wire.Reader reader = new Wire.Reader(snapshot);
        int index = 0;
        while (reader.hasMore()) {
            NamespacedKey key = NamespacedKey.fromString(reader.text());
            int count = reader.i32();
            String[] names = new String[count];
            String[][] values = new String[count][];
            for (int i = 0; i < count; i++) {
                names[i] = reader.text();
                values[i] = new String[reader.i32()];
                for (int j = 0; j < values[i].length; j++) {
                    values[i][j] = reader.text();
                }
            }
            out.add(new Info(index++, key == null ? NamespacedKey.minecraft("air") : key, names, values));
        }
        return out;
    }

    /** Looks up a block by key, or null when unknown. */
    public static @Nullable Info of(NamespacedKey key) {
        int index = GameData.get().blockIndex(key);
        List<Info> t = table();
        return index >= 0 && index < t.size() ? t.get(index) : null;
    }

    /** Looks up a block by material, or null when it is no block. */
    public static @Nullable Info of(Material material) {
        return of(material.getKey());
    }

    /** Looks up the block that owns a state, or null when unknown. */
    public static @Nullable Info ofState(int state) {
        int index = GameData.get().blockIndexOfState(state);
        List<Info> t = table();
        return index >= 0 && index < t.size() ? t.get(index) : null;
    }

    /** Returns every block with properties in registry order. */
    public static List<Info> blocks() {
        return table();
    }

    /** Snake cases a method name part, so InWall becomes in_wall. */
    static String snake(String camel) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < camel.length(); i++) {
            char c = camel.charAt(i);
            if (Character.isUpperCase(c)) {
                if (i > 0) {
                    out.append('_');
                }
                out.append(Character.toLowerCase(c));
            } else {
                out.append(c);
            }
        }
        return out.toString().toLowerCase(Locale.ROOT);
    }
}
