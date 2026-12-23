// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import net.minecraft.world.Container;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.EnchantingInventory;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The two cells of an enchanting table. */
public class CraftInventoryEnchanting extends CraftInventory implements EnchantingInventory {

    /** Shows the cells of a table. */
    public CraftInventoryEnchanting(Container inventory) {
        super(inventory, InventoryType.ENCHANTING);
    }

    @Override
    public @Nullable ItemStack getItem() {
        return getItem(0);
    }

    @Override
    public void setItem(@Nullable ItemStack item) {
        setItem(0, item);
    }

    @Override
    public @Nullable ItemStack getSecondary() {
        return getItem(1);
    }

    @Override
    public void setSecondary(@Nullable ItemStack item) {
        setItem(1, item);
    }
}
