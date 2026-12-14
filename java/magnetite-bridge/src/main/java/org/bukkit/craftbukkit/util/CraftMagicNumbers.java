package org.bukkit.craftbukkit.util;

import dev.magnetite.bridge.server.MagnetiteUnsafe;
import dev.magnetite.bridge.vanilla.Blocks;
import dev.magnetite.bridge.vanilla.Keys;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import org.bukkit.Material;
import org.bukkit.Registry;

/** The unsafe values under their CraftBukkit name, with the block and item conversions. */
public final class CraftMagicNumbers extends MagnetiteUnsafe {

    /** The single instance, returned by Bukkit getUnsafe. */
    public static final CraftMagicNumbers INSTANCE = new CraftMagicNumbers();

    private CraftMagicNumbers() {
    }

    /** Returns the block of a material. */
    public static Block getBlock(Material material) {
        return Blocks.block(material);
    }

    /** Returns the state of a material with an old data value. */
    public static BlockState getBlock(Material material, byte data) {
        return Blocks.state(material, data);
    }

    /** Returns the material of a block. */
    public static Material getMaterial(Block block) {
        return Registry.MATERIAL.getOrThrow(Keys.of(BuiltInRegistries.BLOCK, block));
    }

    /** Returns the item of a material. */
    public static Item getItem(Material material) {
        return Keys.find(BuiltInRegistries.ITEM, INSTANCE.fromLegacy(material).getKey());
    }

    /** Returns the material of an item. */
    public static Material getMaterial(Item item) {
        return Registry.MATERIAL.getOrThrow(Keys.of(BuiltInRegistries.ITEM, item));
    }

    /** Returns the old data value of a state, zero since Magnetite keeps no such values. */
    public static byte toLegacyData(BlockState data) {
        return 0;
    }
}
