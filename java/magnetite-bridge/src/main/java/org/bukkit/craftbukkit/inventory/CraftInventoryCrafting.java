// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import java.util.Arrays;
import net.minecraft.world.CompoundContainer;
import net.minecraft.world.Container;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Recipe;
import org.jspecify.annotations.Nullable;

/** A crafting grid and its result over two containers. */
public class CraftInventoryCrafting extends CraftInventory implements CraftingInventory {

    private final Container grid;

    /** Shows a grid behind its result. */
    public CraftInventoryCrafting(Container grid, Container result) {
        super(new CompoundContainer(result, grid), InventoryType.WORKBENCH);
        this.grid = grid;
    }

    @Override
    public Container getInventory() {
        return grid;
    }

    @Override
    public @Nullable ItemStack getResult() {
        return getItem(0);
    }

    @Override
    public void setResult(@Nullable ItemStack result) {
        setItem(0, result);
    }

    @Override
    public @Nullable ItemStack[] getMatrix() {
        return Arrays.copyOfRange(getContents(), 1, getSize());
    }

    @Override
    public void setMatrix(@Nullable ItemStack[] contents) {
        int cells = grid.getContainerSize();
        if (contents.length > cells) {
            throw new IllegalArgumentException("The grid holds " + cells + " stacks and got " + contents.length);
        }
        for (int i = 0; i < cells; i++) {
            setItem(i + 1, i < contents.length ? contents[i] : null);
        }
    }

    @Override
    public @Nullable Recipe getRecipe() {
        World world = Bukkit.getWorlds().getFirst();
        return Bukkit.getCraftingRecipe(getMatrix(), world);
    }
}
