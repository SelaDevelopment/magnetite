package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Wire;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.IntFunction;
import org.bukkit.Material;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.EntityType;
import org.bukkit.material.MaterialData;
import org.jspecify.annotations.Nullable;

/** Legacy material data of block states. */
@SuppressWarnings({"deprecation", "removal"})
public final class LegacyData {

    private static volatile @Nullable LegacyData tables;

    // Legacy material ordinal and data packed.
    private final Map<Integer, Integer> materialToData = new HashMap<>();
    // Network state to packed legacy material and data.
    private final Map<Integer, Integer> dataToMaterial = new HashMap<>();
    // Block key to packed legacy material and data.
    private final Map<String, Integer> blockToMaterial = new HashMap<>();
    // Item key to packed legacy material and data.
    private final Map<String, Integer> itemToMaterial = new HashMap<>();

    // Packed legacy material and data to item key.
    private final Map<Integer, String> materialToItem = new HashMap<>();

    private LegacyData() {
    }

    // Monsters that got their spawn egg after the number ids were gone.
    private static final Set<EntityType> NEWER_EGGS = Set.of(EntityType.ENDER_DRAGON, EntityType.WITHER,
            EntityType.SNOW_GOLEM, EntityType.IRON_GOLEM);

    private static int pack(Material legacy, int data) {
        return legacy.ordinal() << Byte.SIZE | data & 0xFF;
    }

    private static MaterialData unpack(int packed) {
        return Material.values()[packed >>> Byte.SIZE].getNewData((byte) packed);
    }

    private void addItem(Material legacy, int data, String item) {
        int packed = pack(legacy, data);
        itemToMaterial.putIfAbsent(item, packed);
        materialToItem.put(packed, item);
    }

    // The data value of a tool is its damage.
    private static boolean isTool(@Nullable String item) {
        Material modern = item == null ? null : Material.matchMaterial(item);
        return modern != null && modern.getMaxDurability() > 0;
    }

    // The data value of a spawn egg is the number of its mob.
    private void addSpawnEggs() {
        for (EntityType type : EntityType.values()) {
            if (type.getTypeId() <= 0 || NEWER_EGGS.contains(type)) {
                continue;
            }
            Material egg = Material.matchMaterial(type.getKey() + "_spawn_egg");
            if (egg != null) {
                addItem(Material.LEGACY_MONSTER_EGG, type.getTypeId(), egg.getKey().toString());
            }
        }
        materialToItem.put(pack(Material.LEGACY_MONSTER_EGG, 0), Material.PIG_SPAWN_EGG.getKey().toString());
    }

    /** Builds the maps from the raw tables of block keys with states and items with names. */
    static LegacyData build(Map<Integer, Integer> blocks, Map<Integer, String> items,
            IntFunction<@Nullable String> blockKey) {
        LegacyData t = new LegacyData();
        for (Material m : Material.values()) {
            if (!m.isLegacy()) {
                continue;
            }
            int id = m.getId();
            boolean tool = isTool(items.get(id << 4));
            for (int data = 0; data < 16; data++) {
                int packed = pack(m, data);
                Integer state = id < 256 ? blocks.get(id << 4 | data) : null;
                if (state != null) {
                    t.materialToData.putIfAbsent(packed, state);
                    t.dataToMaterial.putIfAbsent(state, packed);
                    String key = blockKey.apply(state);
                    if (key != null) {
                        t.blockToMaterial.putIfAbsent(key, packed);
                    }
                }
                String item = items.get(id << 4 | data);
                if (item != null && m != Material.LEGACY_MONSTER_EGG && (data == 0 || !tool)) {
                    t.addItem(m, data, item);
                }
            }
        }
        t.addSpawnEggs();
        return t;
    }

    private static LegacyData tables() {
        LegacyData t = tables;
        if (t != null) {
            return t;
        }
        Map<Integer, Integer> blocks = new HashMap<>();
        Map<Integer, String> items = new HashMap<>();
        Wire.Reader in = WorldQueries.legacyTable();
        if (in != null) {
            int n = in.i32();
            for (int i = 0; i < n; i++) {
                int key = in.i32();
                blocks.put(key, in.i32());
            }
            int m = in.i32();
            for (int i = 0; i < m; i++) {
                int id = in.i32();
                int data = in.i32();
                items.put(id << 4 | data, in.text());
            }
        }
        t = build(blocks, items, state -> {
            BlockData d = StateBlockData.ofState(state);
            return d == null ? null : d.getMaterial().getKey().toString();
        });
        if (in != null) {
            tables = t;
        }
        return t;
    }

    /** The legacy material data of a state. */
    MaterialData toLegacy(int state, String blockKey, String itemKey) {
        Integer packed = dataToMaterial.get(state);
        if (packed == null) {
            packed = blockToMaterial.get(blockKey);
        }
        if (packed == null) {
            packed = itemToMaterial.get(itemKey);
        }
        return packed == null ? new MaterialData(Material.LEGACY_AIR) : unpack(packed);
    }

    /** The state of legacy material data. */
    int fromLegacy(Material legacy, byte data) {
        Integer state = materialToData.get(pack(legacy, data));
        return state == null ? 0 : state;
    }

    /** The legacy data value of block data. */
    public static byte rawData(BlockData data) {
        return materialData(data).getData();
    }

    /** The legacy material data of block data. */
    public static MaterialData materialData(BlockData data) {
        return tables().toLegacy(StateBlockData.stateOf(data), data.getMaterial().getKey().toString(),
                data.getPlacementMaterial().getKey().toString());
    }

    /** The legacy material of a modern block material. */
    public static Material legacyOf(Material material) {
        if (material.isLegacy()) {
            return material;
        }
        if (!material.isBlock()) {
            Integer packed = tables().itemToMaterial.get(material.getKey().toString());
            return packed == null ? Material.LEGACY_AIR : unpack(packed).getItemType();
        }
        return materialData(material.createBlockData()).getItemType();
    }

    /** The legacy material data of an item. */
    public static MaterialData itemData(Material item) {
        if (item.isBlock()) {
            return materialData(item.createBlockData());
        }
        Integer packed = tables().itemToMaterial.get(item.getKey().toString());
        return packed == null ? new MaterialData(Material.LEGACY_AIR) : unpack(packed);
    }

    /** The modern material of legacy data. */
    public static Material modern(MaterialData data, boolean itemFirst) {
        LegacyData t = tables();
        Material item = t.item(data);
        if (itemFirst && item != null) {
            return item;
        }
        Material block = t.block(data);
        return block != null ? block : item != null ? item : Material.AIR;
    }

    private @Nullable Material item(MaterialData data) {
        String key = materialToItem.get(pack(data.getItemType(), data.getData()));
        return key == null ? null : Material.matchMaterial(key);
    }

    private @Nullable Material block(MaterialData data) {
        Integer state = materialToData.get(pack(data.getItemType(), data.getData()));
        BlockData found = state == null ? null : StateBlockData.ofState(state);
        return found == null ? null : found.getMaterial();
    }

    /** Block data from legacy material data. */
    public static BlockData blockData(MaterialData data) {
        return blockData(data.getItemType(), data.getData());
    }

    /** Block data from a legacy material and data value. */
    public static BlockData blockData(Material material, byte data) {
        int state = tables().fromLegacy(legacyOf(material), data);
        BlockData out = StateBlockData.ofState(state);
        return out != null ? out : Material.AIR.createBlockData();
    }
}
