package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.generator.TileKinds;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.tile.TileTypes;
import dev.magnetite.bridge.world.StateBlockData;
import dev.magnetite.bridge.world.TileSnapshot;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import org.bukkit.DyeColor;
import org.bukkit.Material;
import org.bukkit.block.Banner;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** The block data and block states that items hold. */
final class MetaBlocks {

    private static final String BANNER = "_BANNER";

    private MetaBlocks() {
    }

    /** Returns the block data of a block with the properties an item saved. */
    static BlockData data(Material material, @Nullable Object saved) {
        BlockData out = StateBlockData.ofMaterial(material);
        Map<String, String> known = properties(out);
        for (Map.Entry<String, Object> e : ComponentAdapters.map(saved).entrySet()) {
            if (known.containsKey(e.getKey())) {
                out = with(out, material, e.getKey() + "=" + e.getValue());
            }
        }
        return out;
    }

    // Keeps the data when the block does not allow the value.
    private static BlockData with(BlockData data, Material material, String property) {
        try {
            return data.merge(StateBlockData.parse(material, "[" + property + "]"));
        } catch (IllegalArgumentException e) {
            return data;
        }
    }

    /** Returns the properties that differ from the default ones. */
    static Map<String, Object> saved(Object data) {
        BlockData given = (BlockData) data;
        Map<String, String> usual = properties(StateBlockData.ofMaterial(given.getMaterial()));
        Map<String, Object> out = Nbt.compound();
        properties(given).forEach((name, value) -> {
            if (!value.equals(usual.get(name))) {
                out.put(name, value);
            }
        });
        return out;
    }

    private static Map<String, String> properties(BlockData data) {
        return StateBlockData.properties(StateBlockData.stateOf(data));
    }

    /** Returns the banner a shield shows. */
    static Material banner(@Nullable Object color) {
        DyeColor base = color instanceof String name ? MetaComponents.dyeColor(name) : null;
        return Material.valueOf((base == null ? DyeColor.WHITE : base).name() + BANNER);
    }

    /** Creates the state of the block an item places. */
    static BlockState state(@Nullable Material of, Map<String, Object> raw, @Nullable Component name, boolean shield) {
        Material block = of == null ? Material.CHEST : of;
        String kind = TileKinds.of(block);
        BlockData data = StateBlockData.ofMaterial(block);
        if (kind == null) {
            return TileSnapshot.unplaced(data, null, null);
        }
        Map<String, Object> held = new LinkedHashMap<>();
        for (String component : (shield ? MetaKind.BANNER : MetaKind.TILE_ENTITY).components()) {
            MetaComponents.put(held, component, raw.get(component));
        }
        if (name != null) {
            held.put("custom_name", MetaComponents.componentToNbt(name));
        }
        return TileSnapshot.unplaced(data, kind, ItemOps.tile(kind, held));
    }

    /** Returns the components an item needs to hold a state. */
    static Map<String, Object> components(BlockState state, @Nullable Material of, boolean shield) {
        TileSnapshot tile = TileSnapshot.of(state);
        String kind = of == null ? null : TileKinds.of(of);
        Preconditions.checkArgument(tile != null && kind != null
                && TileTypes.shape(kind) == TileTypes.shape(tile.kind()), "Invalid blockState for %s", of);
        ItemOps.HeldTile held = ItemOps.held(shield ? Material.SHIELD : of, tile.kind(), tile.nbt());
        Map<String, Object> out = new LinkedHashMap<>();
        held.components().forEach((name, value) -> out.put(name.substring(name.indexOf(':') + 1), value));
        if (shield) {
            out.keySet().retainAll(List.of("banner_patterns", "custom_name"));
            out.put("base_color", ComponentAdapters.lower(((Banner) state).getBaseColor()));
        } else if (!held.data().isEmpty()) {
            Map<String, Object> data = held.data();
            data.put("id", tile.kind());
            out.put("block_entity_data", data);
        }
        return out;
    }
}
