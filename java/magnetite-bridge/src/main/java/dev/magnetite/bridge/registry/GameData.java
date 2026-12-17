package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Vanilla block, item and tag data from the Rust registry snapshots. */
public final class GameData {

    /** Block registry key. */
    public static final String BLOCK = "minecraft:block";
    /** Item registry key. */
    public static final String ITEM = "minecraft:item";

    /** The default state is solid. */
    public static final int SOLID = 1;
    /** Air. */
    public static final int AIR = 2;
    /** Replaceable. */
    public static final int REPLACEABLE = 4;
    /** A fluid. */
    public static final int FLUID = 8;

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final Object LOCK = new Object();
    private static volatile @Nullable GameData instance;

    /** One registry entry. */
    private record Entry(NamespacedKey key, int[] facts, @Nullable Material material) {
        int fact(int index) {
            return index < facts.length ? facts[index] : -1;
        }
    }

    private final List<Entry> blocks;
    private final List<Entry> items;
    // First state id of each block.
    private final int[] firstStates;
    private final Map<NamespacedKey, Integer> blockIds = new HashMap<>();
    private final Map<NamespacedKey, Integer> itemIds = new HashMap<>();
    private final Map<Material, Integer> blockByMaterial = new HashMap<>();
    private final Map<Material, Integer> itemByMaterial = new HashMap<>();
    private final Map<String, Map<NamespacedKey, List<NamespacedKey>>> tags = new ConcurrentHashMap<>();
    private final Map<String, List<NamespacedKey>> names = new ConcurrentHashMap<>();

    private GameData(List<Entry> blocks, List<Entry> items, byte @Nullable [] blockTags, byte @Nullable [] itemTags) {
        this.blocks = blocks;
        this.items = items;
        this.firstStates = new int[blocks.size()];
        for (int i = 0; i < blocks.size(); i++) {
            Entry block = blocks.get(i);
            firstStates[i] = block.fact(0);
            blockIds.put(block.key(), i);
            if (block.material() != null) {
                blockByMaterial.putIfAbsent(block.material(), i);
            }
        }
        for (int i = 0; i < items.size(); i++) {
            Entry item = items.get(i);
            itemIds.put(item.key(), i);
            if (item.material() != null) {
                itemByMaterial.putIfAbsent(item.material(), i);
            }
        }
        names.put(BLOCK, blocks.stream().map(Entry::key).toList());
        names.put(ITEM, items.stream().map(Entry::key).toList());
        tags.put(BLOCK, readTags(blockTags, names(BLOCK)));
        tags.put(ITEM, readTags(itemTags, names(ITEM)));
    }

    /** Returns the data. */
    public static GameData get() {
        GameData data = instance;
        if (data != null) {
            return data;
        }
        synchronized (LOCK) {
            data = instance;
            if (data == null) {
                data = load();
                instance = data;
            }
            return data;
        }
    }

    private static GameData load() {
        try {
            return new GameData(entries(Native.registrySnapshot(BLOCK)), entries(Native.registrySnapshot(ITEM)),
                    Native.tagSnapshot(BLOCK), Native.tagSnapshot(ITEM));
        } catch (RuntimeException | LinkageError e) {
            LOGGER.log(Level.WARNING, "Could not read registry snapshots, using name rules", e);
            return new GameData(List.of(), List.of(), null, null);
        }
    }

    private static List<Entry> entries(byte @Nullable [] snapshot) {
        List<Entry> out = new ArrayList<>();
        if (snapshot == null) {
            return out;
        }
        Wire.Reader reader = new Wire.Reader(snapshot);
        while (reader.hasMore()) {
            NamespacedKey key = NamespacedKey.fromString(reader.text());
            int[] facts = new int[reader.i32()];
            for (int i = 0; i < facts.length; i++) {
                facts[i] = reader.i32();
            }
            out.add(new Entry(key == null ? NamespacedKey.minecraft("unknown") : key, facts, material(key)));
        }
        return out;
    }

    private static Map<NamespacedKey, List<NamespacedKey>> readTags(byte @Nullable [] snapshot,
            List<NamespacedKey> entries) {
        Map<NamespacedKey, List<NamespacedKey>> out = new LinkedHashMap<>();
        if (snapshot == null) {
            return out;
        }
        Wire.Reader reader = new Wire.Reader(snapshot);
        while (reader.hasMore()) {
            NamespacedKey tag = NamespacedKey.fromString(reader.text());
            int count = reader.i32();
            List<NamespacedKey> members = new ArrayList<>(count);
            for (int i = 0; i < count; i++) {
                int id = reader.i32();
                if (id >= 0 && id < entries.size()) {
                    members.add(entries.get(id));
                }
            }
            if (tag != null) {
                out.put(tag, List.copyOf(members));
            }
        }
        return out;
    }

    /** Finds the material of a vanilla key. */
    public static @Nullable Material material(@Nullable NamespacedKey key) {
        if (key == null || !key.getNamespace().equals(NamespacedKey.MINECRAFT)) {
            return null;
        }
        return Material.getMaterial(KeyedProxy.enumName(key));
    }

    /** Tells whether Rust sent block data. */
    public boolean hasBlocks() {
        return !blocks.isEmpty();
    }

    /** Tells whether Rust sent item data. */
    public boolean hasItems() {
        return !items.isEmpty();
    }

    /** Maps a block state id to its block material. */
    public Material blockMaterial(int state) {
        if (state < 0 || firstStates.length == 0) {
            return Material.AIR;
        }
        int index = Arrays.binarySearch(firstStates, state);
        if (index < 0) {
            index = -index - 2;
        }
        if (index < 0) {
            return Material.AIR;
        }
        Entry block = blocks.get(index);
        if (state >= block.fact(0) + Math.max(block.fact(1), 1)) {
            return Material.AIR;
        }
        Material material = block.material();
        return material != null ? material : Material.AIR;
    }

    /** Returns the number of blocks in the registry. */
    public int blockCount() {
        return blocks.size();
    }

    /** Returns the registry index of a block key. */
    public int blockIndex(NamespacedKey key) {
        Integer index = blockIds.get(key);
        return index == null ? -1 : index;
    }

    /** Returns the registry index of the block that owns a state. */
    public int blockIndexOfState(int state) {
        if (state < 0 || firstStates.length == 0) {
            return -1;
        }
        int index = Arrays.binarySearch(firstStates, state);
        if (index < 0) {
            index = -index - 2;
        }
        if (index < 0 || state >= blocks.get(index).fact(0) + Math.max(blocks.get(index).fact(1), 1)) {
            return -1;
        }
        return index;
    }

    /** Returns the key of a block by registry index. */
    public NamespacedKey blockKey(int index) {
        return blocks.get(index).key();
    }

    /** Returns a fact of a block by registry index. */
    public int blockFact(int index, int fact) {
        return blocks.get(index).fact(fact);
    }

    /** Returns the default state of a block material. */
    public int defaultState(Material material) {
        Integer index = blockByMaterial.get(material);
        return index == null ? -1 : blocks.get(index).fact(2);
    }

    /** Returns the flag bits of a block. */
    public int blockFlags(NamespacedKey key) {
        Integer index = blockIds.get(key);
        return index == null ? -1 : blocks.get(index).fact(3);
    }

    /** Maps an item network id to its material. */
    public @Nullable Material itemMaterial(int id) {
        return id >= 0 && id < items.size() ? items.get(id).material() : null;
    }

    /** Returns the item network id of a material. */
    public int itemId(Material material) {
        Integer id = itemByMaterial.get(material);
        return id == null ? -1 : id;
    }

    /** Returns the max stack size of an item. */
    public int maxStackSize(NamespacedKey key) {
        Integer id = itemIds.get(key);
        return id == null ? -1 : items.get(id).fact(0);
    }

    /** Returns the max damage of an item. */
    public int maxDamage(NamespacedKey key) {
        Integer id = itemIds.get(key);
        return id == null ? -1 : items.get(id).fact(1);
    }

    /** Returns the keys of a registry in the order of their ids. */
    public List<NamespacedKey> names(String registry) {
        List<NamespacedKey> known = names.get(registry);
        if (known != null) {
            return known;
        }
        byte[] snapshot = snapshot(registry, false);
        if (snapshot == null) {
            return List.of();
        }
        known = entries(snapshot).stream().map(Entry::key).toList();
        names.put(registry, known);
        return known;
    }

    /** Returns the id of an entry in its registry. */
    public int indexOf(String registry, NamespacedKey key) {
        return names(registry).indexOf(key);
    }

    /** Returns the tags of a registry. */
    public Map<NamespacedKey, List<NamespacedKey>> tags(String registry) {
        Map<NamespacedKey, List<NamespacedKey>> known = tags.get(registry);
        if (known != null) {
            return known;
        }
        byte[] snapshot = snapshot(registry, true);
        if (snapshot == null) {
            return Map.of();
        }
        known = readTags(snapshot, names(registry));
        tags.put(registry, known);
        return known;
    }

    /** Reads the entries of every registry again that plugins can extend. */
    public static void forgetEntries() {
        GameData now = instance;
        if (now != null) {
            now.names.keySet().removeIf(registry -> !registry.equals(BLOCK) && !registry.equals(ITEM));
        }
        EntryData.forget();
        DamageTypeFacts.forget();
        MagnetiteRegistryAccess.refresh();
        forgetTags();
    }

    /** Reads every tag again after a data pack reload. */
    public static void forgetTags() {
        GameData now = instance;
        if (now != null) {
            now.tags.clear();
        }
        EntityTypeTag.forget();
    }

    private static byte @Nullable [] snapshot(String registry, boolean tags) {
        try {
            return tags ? Native.tagSnapshot(registry) : Native.registrySnapshot(registry);
        } catch (RuntimeException | LinkageError e) {
            // No native table means no data.
            return null;
        }
    }
}
