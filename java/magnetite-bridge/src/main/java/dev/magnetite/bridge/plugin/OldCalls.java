package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.world.LegacyData;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.bukkit.ChunkSnapshot;
import org.bukkit.Effect;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Particle;
import org.bukkit.World;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.entity.FallingBlock;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.block.BlockCanBuildEvent;
import org.bukkit.event.block.BlockPhysicsEvent;
import org.bukkit.event.entity.EntityChangeBlockEvent;
import org.bukkit.inventory.FurnaceRecipe;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.RecipeChoice;
import org.bukkit.inventory.ShapedRecipe;
import org.bukkit.inventory.ShapelessRecipe;
import org.bukkit.material.MaterialData;
import org.jspecify.annotations.Nullable;

/** Calls with block and item numbers that plugins without an api-version make on the plugin API. */
@SuppressWarnings({"deprecation", "removal"})
public final class OldCalls {

    private OldCalls() {
    }

    private static int number(Material material) {
        return LegacyData.legacyOf(material).getId();
    }

    // Materials

    /** Returns the place of a material among the numbered ones. */
    public static int ordinal(Material material) {
        return OldMaterials.place(material);
    }

    /** Returns the name of a material without the prefix of the numbered ones. */
    public static String name(Material material) {
        String name = material.name();
        return material.isLegacy() ? name.substring(Material.LEGACY_PREFIX.length()) : name;
    }

    /** Returns the name of a material without the prefix of the numbered ones. */
    public static String toString(Material material) {
        return name(material);
    }

    /** Returns the number of material data. */
    public static int getItemTypeId(MaterialData data) {
        return number(data.getItemType());
    }

    /** Returns the class of the data a particle takes. */
    public static Class<?> getDataType(Particle particle) {
        Class<?> type = particle.getDataType();
        return type == BlockData.class ? MaterialData.class : type;
    }

    // Blocks

    private static BlockData placed(Material type) {
        if (!type.isBlock()) {
            throw new IllegalArgumentException(type + " is not a block");
        }
        return LegacyData.blockData(type, (byte) 0);
    }

    /** Returns the numbered material of a block. */
    public static Material getType(Block block) {
        return LegacyData.legacyOf(block.getBlockData());
    }

    /** Sets a block to a numbered material. */
    public static void setType(Block block, Material type) {
        setType(block, type, true);
    }

    /** Sets a block to a numbered material. */
    public static void setType(Block block, Material type, boolean physics) {
        block.setBlockData(placed(type), physics);
    }

    /** Returns the number of a block. */
    public static int getTypeId(Block block) {
        return getType(block).getId();
    }

    /** Sets a block by number. */
    public static boolean setTypeId(Block block, int id) {
        return setTypeIdAndData(block, id, (byte) 0, true);
    }

    /** Sets a block by number. */
    public static boolean setTypeId(Block block, int id, boolean physics) {
        return setTypeIdAndData(block, id, (byte) 0, physics);
    }

    /** Sets a block by number and data value. */
    public static boolean setTypeIdAndData(Block block, int id, byte data, boolean physics) {
        Material type = OldMaterials.getMaterial(id);
        if (type == null || !type.isBlock()) {
            return false;
        }
        block.setBlockData(LegacyData.blockData(type, data), physics);
        return true;
    }

    /** Sets the data value of a block. */
    public static void setData(Block block, byte data) {
        setData(block, data, true);
    }

    /** Sets the data value of a block. */
    public static void setData(Block block, byte data, boolean physics) {
        block.setBlockData(LegacyData.blockData(getType(block), data), physics);
    }

    /** Returns the numbered material of a block state. */
    public static Material getType(BlockState state) {
        return LegacyData.legacyOf(state.getBlockData());
    }

    /** Sets a block state to a numbered material. */
    public static void setType(BlockState state, Material type) {
        state.setBlockData(placed(type));
    }

    /** Returns the number of a block state. */
    public static int getTypeId(BlockState state) {
        return getType(state).getId();
    }

    /** Sets a block state by number. */
    public static boolean setTypeId(BlockState state, int id) {
        Material type = OldMaterials.getMaterial(id);
        if (type == null || !type.isBlock()) {
            return false;
        }
        setType(state, type);
        return true;
    }

    /** Returns the numbered material of a block in a snapshot. */
    public static Material getBlockType(ChunkSnapshot chunk, int x, int y, int z) {
        return LegacyData.legacyOf(chunk.getBlockData(x, y, z));
    }

    /** Returns the number of a block in a snapshot. */
    public static int getBlockTypeId(ChunkSnapshot chunk, int x, int y, int z) {
        return getBlockType(chunk, x, y, z).getId();
    }

    /** Returns the data value of a block in a snapshot. */
    public static int getBlockData(ChunkSnapshot chunk, int x, int y, int z) {
        return LegacyData.rawData(chunk.getBlockData(x, y, z));
    }

    // Worlds

    /** Returns the number of a block. */
    public static int getBlockTypeIdAt(World world, int x, int y, int z) {
        return getTypeId(world.getBlockAt(x, y, z));
    }

    /** Returns the number of a block. */
    public static int getBlockTypeIdAt(World world, Location at) {
        return getTypeId(world.getBlockAt(at));
    }

    /** Drops a falling block by number and data value. */
    public static FallingBlock spawnFallingBlock(World world, Location at, int id, byte data) {
        return world.spawnFallingBlock(at, LegacyData.blockData(OldMaterials.ofNumber(id), data));
    }

    /** Plays an effect whose data may be a block number. */
    public static void playEffect(World world, Location at, Effect effect, int data) {
        playEffect(world, at, effect, data, 64);
    }

    /** Plays an effect whose data may be a block number. */
    public static void playEffect(World world, Location at, Effect effect, int data, int radius) {
        if (effect == Effect.STEP_SOUND) {
            world.playEffect(at, effect, broken(data), radius);
        } else {
            world.playEffect(at, effect, data, radius);
        }
    }

    // A broken block has its data value above the number.
    private static BlockData broken(int data) {
        return LegacyData.blockData(OldMaterials.ofNumber(data & 0xFFF), (byte) (data >> 12 & 0xF));
    }

    // Entities

    /** Plays an effect whose data may be a block number. */
    public static void playEffect(Player player, Location at, Effect effect, int data) {
        if (effect == Effect.STEP_SOUND) {
            player.playEffect(at, effect, broken(data));
        } else {
            player.playEffect(at, effect, data);
        }
    }

    /** Shows a player another block by number and data value. */
    public static void sendBlockChange(Player player, Location at, int id, byte data) {
        player.sendBlockChange(at, LegacyData.blockData(OldMaterials.ofNumber(id), data));
    }

    /** Returns the blocks in sight. */
    public static List<Block> getLineOfSight(LivingEntity entity, @Nullable Set<?> clear, int distance) {
        return entity.getLineOfSight(OldMaterials.all(clear), distance);
    }

    /** Returns the blocks in sight. */
    public static List<Block> getLineOfSight(LivingEntity entity, @Nullable HashSet<?> clear, int distance) {
        return entity.getLineOfSight(OldMaterials.all(clear), distance);
    }

    /** Returns the block an entity looks at. */
    public static Block getTargetBlock(LivingEntity entity, @Nullable Set<?> clear, int distance) {
        return entity.getTargetBlock(OldMaterials.all(clear), distance);
    }

    /** Returns the block an entity looks at. */
    public static Block getTargetBlock(LivingEntity entity, @Nullable HashSet<?> clear, int distance) {
        return entity.getTargetBlock(OldMaterials.all(clear), distance);
    }

    /** Returns the last two blocks in sight. */
    public static List<Block> getLastTwoTargetBlocks(LivingEntity entity, @Nullable Set<?> clear, int distance) {
        return entity.getLastTwoTargetBlocks(OldMaterials.all(clear), distance);
    }

    /** Returns the last two blocks in sight. */
    public static List<Block> getLastTwoTargetBlocks(LivingEntity entity, @Nullable HashSet<?> clear, int distance) {
        return entity.getLastTwoTargetBlocks(OldMaterials.all(clear), distance);
    }

    /** Returns the numbered material of a falling block. */
    public static Material getMaterial(FallingBlock falling) {
        return LegacyData.legacyOf(falling.getBlockData());
    }

    /** Returns the number of a falling block. */
    public static int getBlockId(FallingBlock falling) {
        return getMaterial(falling).getId();
    }

    /** Returns the data value of a falling block. */
    public static byte getBlockData(FallingBlock falling) {
        return LegacyData.rawData(falling.getBlockData());
    }

    // Events

    /** Returns the number of the block that wants the place. */
    public static int getMaterialId(BlockCanBuildEvent event) {
        return number(event.getMaterial());
    }

    /** Returns the number of the changed block. */
    public static int getChangedTypeId(BlockPhysicsEvent event) {
        return number(event.getChangedType());
    }

    /** Returns the numbered material of the new block. */
    public static Material getTo(EntityChangeBlockEvent event) {
        return LegacyData.legacyOf(event.getBlockData());
    }

    /** Returns the data value of the new block. */
    public static byte getData(EntityChangeBlockEvent event) {
        return LegacyData.rawData(event.getBlockData());
    }

    // Items

    /** Returns the number of an item. */
    public static int getTypeId(ItemStack stack) {
        return LegacyData.legacyItem(stack.getType()).getId();
    }

    /** Sets the item by number. */
    public static void setTypeId(ItemStack stack, int id) {
        stack.setType(LegacyData.modern(OldMaterials.ofNumber(id), (byte) 0, true));
    }

    /** Returns the damage of a tool or the data value of another item. */
    public static short getDurability(ItemStack stack) {
        Material type = stack.getType();
        return type.isAir() || type.getMaxDurability() > 0 ? stack.getDurability()
                : (short) (LegacyData.itemData(type).getData() & 0xFF);
    }

    /** Returns the material data of an item with its data value. */
    public static MaterialData getData(ItemStack stack) {
        MaterialData given = stack.getData();
        return given != null && given.getData() != 0 ? given : LegacyData.itemData(stack.getType());
    }

    /** Sets the damage of a tool or the data value of another item. */
    public static void setDurability(ItemStack stack, short value) {
        Material type = stack.getType();
        Material next = type.isAir() || type.getMaxDurability() > 0 ? Material.AIR
                : LegacyData.modern(LegacyData.legacyItem(type), (byte) value, true);
        if (next.isAir()) {
            stack.setDurability(value);
        } else if (next != type) {
            stack.setType(next);
        }
    }

    // Inventories

    private static boolean fits(@Nullable ItemStack stack, Set<Material> types) {
        return stack != null && types.contains(stack.getType());
    }

    private static Set<Material> types(Material type) {
        return type.isLegacy() ? LegacyData.family(type) : Collections.singleton(type);
    }

    /** Tells whether an inventory holds an item of a type. */
    public static boolean contains(Inventory inventory, Material type) {
        return first(inventory, type) >= 0;
    }

    /** Tells whether an inventory holds an item of a type. */
    public static boolean contains(Inventory inventory, int id) {
        return first(inventory, id) >= 0;
    }

    /** Tells whether an inventory holds enough items of a type. */
    public static boolean contains(Inventory inventory, Material type, int amount) {
        int found = 0;
        Set<Material> types = types(type);
        for (ItemStack stack : inventory.getStorageContents()) {
            found += fits(stack, types) ? stack.getAmount() : 0;
        }
        return found >= amount;
    }

    /** Tells whether an inventory holds enough items of a type. */
    public static boolean contains(Inventory inventory, int id, int amount) {
        return contains(inventory, OldMaterials.ofNumber(id), amount);
    }

    /** Returns the first slot with an item of a type. */
    public static int first(Inventory inventory, Material type) {
        Set<Material> types = types(type);
        ItemStack[] stacks = inventory.getStorageContents();
        for (int i = 0; i < stacks.length; i++) {
            if (fits(stacks[i], types)) {
                return i;
            }
        }
        return -1;
    }

    /** Returns the first slot with an item of a type. */
    public static int first(Inventory inventory, int id) {
        return first(inventory, OldMaterials.ofNumber(id));
    }

    /** Returns every slot with an item of a type. */
    public static HashMap<Integer, ? extends ItemStack> all(Inventory inventory, Material type) {
        Set<Material> types = types(type);
        HashMap<Integer, ItemStack> out = new HashMap<>();
        ItemStack[] stacks = inventory.getStorageContents();
        for (int i = 0; i < stacks.length; i++) {
            if (fits(stacks[i], types)) {
                out.put(i, stacks[i]);
            }
        }
        return out;
    }

    /** Returns every slot with an item of a type. */
    public static HashMap<Integer, ? extends ItemStack> all(Inventory inventory, int id) {
        return all(inventory, OldMaterials.ofNumber(id));
    }

    /** Removes every item of a type. */
    public static void remove(Inventory inventory, Material type) {
        all(inventory, type).keySet().forEach(inventory::clear);
    }

    /** Removes every item of a type. */
    public static void remove(Inventory inventory, int id) {
        remove(inventory, OldMaterials.ofNumber(id));
    }

    // Recipes

    // A data value of minus one or the highest one fits every kind.
    private static RecipeChoice choice(Material type, int data) {
        if (!type.isLegacy()) {
            return new RecipeChoice.MaterialChoice(type);
        }
        if (data == -1 || data == Short.MAX_VALUE) {
            List<Material> every = LegacyData.family(type).stream().filter(m -> m.isItem() && !m.isAir()).toList();
            if (!every.isEmpty()) {
                return new RecipeChoice.MaterialChoice(every);
            }
        }
        Material exact = LegacyData.modern(type, (byte) data, true);
        return new RecipeChoice.MaterialChoice(exact.isAir() ? LegacyData.modern(type, (byte) 0, true) : exact);
    }

    /** Sets an ingredient with a data value. */
    public static ShapedRecipe setIngredient(ShapedRecipe recipe, char key, Material type, int data) {
        return recipe.setIngredient(key, choice(type, data));
    }

    /** Sets an ingredient with a data value. */
    public static ShapedRecipe setIngredient(ShapedRecipe recipe, char key, MaterialData type) {
        return recipe.setIngredient(key, choice(type.getItemType(), type.getData()));
    }

    /** Adds an ingredient with a data value. */
    public static ShapelessRecipe addIngredient(ShapelessRecipe recipe, Material type, int data) {
        return recipe.addIngredient(choice(type, data));
    }

    /** Adds an ingredient with a data value. */
    public static ShapelessRecipe addIngredient(ShapelessRecipe recipe, MaterialData type) {
        return addIngredient(recipe, type.getItemType(), type.getData());
    }

    /** Adds an ingredient with a data value several times. */
    public static ShapelessRecipe addIngredient(ShapelessRecipe recipe, int count, Material type, int data) {
        for (int i = 0; i < count; i++) {
            recipe.addIngredient(choice(type, data));
        }
        return recipe;
    }

    /** Adds an ingredient with a data value several times. */
    public static ShapelessRecipe addIngredient(ShapelessRecipe recipe, int count, MaterialData type) {
        return addIngredient(recipe, count, type.getItemType(), type.getData());
    }

    /** Sets the input of a furnace with a data value. */
    public static FurnaceRecipe setInput(FurnaceRecipe recipe, Material type, int data) {
        return recipe.setInputChoice(choice(type, data));
    }

    /** Sets the input of a furnace with a data value. */
    public static FurnaceRecipe setInput(FurnaceRecipe recipe, MaterialData type) {
        return setInput(recipe, type.getItemType(), type.getData());
    }
}
