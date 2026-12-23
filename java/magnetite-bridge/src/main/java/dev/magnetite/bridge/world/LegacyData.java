package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.registry.GameData;
import java.util.Collections;
import java.util.EnumMap;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.Map;
import java.util.Set;
import java.util.function.IntFunction;
import org.bukkit.Material;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.EntityType;
import org.bukkit.material.MaterialData;
import org.jspecify.annotations.Nullable;

/** Legacy material data of block states and items. */
@SuppressWarnings({"deprecation", "removal"})
public final class LegacyData {

    private static volatile @Nullable LegacyData tables;

    // Monsters that got their spawn egg after the number ids were gone.
    private static final Set<EntityType> NEWER_EGGS = Set.of(EntityType.ENDER_DRAGON, EntityType.WITHER,
            EntityType.SNOW_GOLEM, EntityType.IRON_GOLEM);

    // Packed legacy material and data to network state.
    private final Map<Integer, Integer> states = new HashMap<>();
    // Network state to packed legacy material and data.
    private final Map<Integer, Integer> packedOfState = new HashMap<>();
    private final Map<Material, Integer> packedOfBlock = new EnumMap<>(Material.class);
    private final Map<Material, Integer> packedOfItem = new EnumMap<>(Material.class);
    // Packed legacy material and data to item.
    private final Map<Integer, Material> items = new HashMap<>();
    // Every modern material a legacy one stands for.
    private final Map<Material, Set<Material>> families = new EnumMap<>(Material.class);
    // Legacy materials by modern ordinal.
    private final @Nullable Material[] blockNames = new Material[Material.values().length];

    private LegacyData() {
    }

    private static int pack(Material legacy, int data) {
        return legacy.ordinal() << Byte.SIZE | data & 0xFF;
    }

    private static Material materialOf(int packed) {
        return Material.values()[packed >>> Byte.SIZE];
    }

    private static MaterialData unpack(int packed) {
        return materialOf(packed).getNewData((byte) packed);
    }

    private void addItem(Material legacy, int data, Material item) {
        int packed = pack(legacy, data);
        packedOfItem.putIfAbsent(item, packed);
        items.put(packed, item);
        addFamily(legacy, item);
    }

    private void addFamily(Material legacy, Material modern) {
        families.computeIfAbsent(legacy, m -> EnumSet.noneOf(Material.class)).add(modern);
    }

    private static @Nullable Material material(@Nullable String key) {
        return key == null ? null : Material.matchMaterial(key);
    }

    // The data value of a spawn egg is the number of its mob.
    private void addSpawnEggs() {
        for (EntityType type : EntityType.values()) {
            if (type.getTypeId() <= 0 || NEWER_EGGS.contains(type)) {
                continue;
            }
            Material egg = Material.matchMaterial(type.getKey() + "_spawn_egg");
            if (egg != null) {
                addItem(Material.LEGACY_MONSTER_EGG, type.getTypeId(), egg);
            }
        }
        items.put(pack(Material.LEGACY_MONSTER_EGG, 0), Material.PIG_SPAWN_EGG);
    }

    /** Builds the maps from the raw tables of block keys with states and items with names. */
    static LegacyData build(Map<Integer, Integer> blocks, Map<Integer, String> items,
            IntFunction<@Nullable Material> blockOf) {
        LegacyData t = new LegacyData();
        for (Material m : Material.values()) {
            if (!m.isLegacy()) {
                continue;
            }
            int id = m.getId();
            // The data value of a tool is its damage.
            Material plain = material(items.get(id << 4));
            boolean tool = plain != null && plain.getMaxDurability() > 0;
            for (int data = 0; data < 16; data++) {
                int packed = pack(m, data);
                Integer state = id < 256 ? blocks.get(id << 4 | data) : null;
                if (state != null) {
                    t.states.putIfAbsent(packed, state);
                    t.packedOfState.putIfAbsent(state, packed);
                    Material block = blockOf.apply(state);
                    if (block != null) {
                        t.packedOfBlock.putIfAbsent(block, packed);
                        if (!block.isAir() || m == Material.LEGACY_AIR) {
                            t.addFamily(m, block);
                        }
                    }
                }
                Material item = m == Material.LEGACY_MONSTER_EGG ? null : material(items.get(id << 4 | data));
                if (item != null && (data == 0 || !tool)) {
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
        t = build(blocks, items, state -> GameData.get().blockMaterial(state));
        if (in != null) {
            tables = t;
        }
        return t;
    }

    // The packed legacy material and data of a state.
    private @Nullable Integer packed(int state, Material block, Material item) {
        Integer packed = packedOfState.get(state);
        if (packed == null) {
            packed = packedOfBlock.get(block);
        }
        return packed == null ? packedOfItem.get(item) : packed;
    }

    /** The legacy data value of block data. */
    public static byte rawData(BlockData data) {
        return materialData(data).getData();
    }

    /** The legacy material data of block data. */
    public static MaterialData materialData(BlockData data) {
        Integer packed = tables().packed(StateBlockData.stateOf(data), data.getMaterial(), data.getPlacementMaterial());
        return packed == null ? new MaterialData(Material.LEGACY_AIR) : unpack(packed);
    }

    /** The legacy material of a block as it stands in the world. */
    public static Material legacyOf(BlockData data) {
        LegacyData t = tables();
        Integer packed = t.packedOfState.get(StateBlockData.stateOf(data));
        return packed == null ? legacyOf(data.getMaterial()) : materialOf(packed);
    }

    /** The legacy material of a modern block material. */
    public static Material legacyOf(Material material) {
        if (material.isLegacy()) {
            return material;
        }
        LegacyData t = tables();
        Material known = t.blockNames[material.ordinal()];
        if (known == null) {
            known = material.isBlock() ? materialData(material.createBlockData()).getItemType()
                    : itemType(t.packedOfItem.get(material));
            t.blockNames[material.ordinal()] = known;
        }
        return known;
    }

    private static Material itemType(@Nullable Integer packed) {
        return packed == null ? Material.LEGACY_AIR : materialOf(packed);
    }

    /** The legacy material of a modern item material. */
    public static Material legacyItem(Material material) {
        if (material.isLegacy()) {
            return material;
        }
        Integer packed = tables().packedOfItem.get(material);
        return packed == null ? legacyOf(material) : materialOf(packed);
    }

    /** The legacy material data of an item. */
    public static MaterialData itemData(Material item) {
        Integer packed = tables().packedOfItem.get(item);
        if (packed != null) {
            return unpack(packed);
        }
        return item.isBlock() ? materialData(item.createBlockData()) : new MaterialData(Material.LEGACY_AIR);
    }

    /** The modern material of legacy data. */
    public static Material modern(MaterialData data, boolean itemFirst) {
        return modern(data.getItemType(), data.getData(), itemFirst);
    }

    /** The modern material of a legacy material and data value. */
    public static Material modern(Material legacy, byte data, boolean itemFirst) {
        LegacyData t = tables();
        int packed = pack(legacy, data);
        Material item = t.items.get(packed);
        if (itemFirst && item != null) {
            return item;
        }
        Integer state = t.states.get(packed);
        return state != null ? GameData.get().blockMaterial(state) : item != null ? item : Material.AIR;
    }

    /** Every modern material a legacy one stands for. */
    public static Set<Material> family(Material legacy) {
        return Collections.unmodifiableSet(tables().families.getOrDefault(legacy, Set.of()));
    }

    /** Block data from legacy material data. */
    public static BlockData blockData(MaterialData data) {
        return blockData(data.getItemType(), data.getData());
    }

    /** Block data from a legacy material and data value. */
    public static BlockData blockData(Material material, byte data) {
        Material legacy = legacyOf(material);
        boolean newer = legacy == Material.LEGACY_AIR && !material.isLegacy() && !material.isAir();
        Integer state = newer ? null : tables().states.get(pack(legacy, data));
        BlockData out = state == null ? null : StateBlockData.ofState(state);
        if (out != null) {
            return out;
        }
        return newer && material.isBlock() ? material.createBlockData() : Material.AIR.createBlockData();
    }
}
