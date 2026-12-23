// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import net.minecraft.world.CompoundContainer;
import net.minecraft.world.Container;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Shows the inputs of a menu and its result as one inventory. */
public class CraftResultInventory extends CraftInventory {

    private final Container inputs;
    private final Container result;

    /** Shows the inputs and the result. */
    public CraftResultInventory(Container inventory, Container resultInventory) {
        super(new CompoundContainer(inventory, resultInventory));
        this.inputs = inventory;
        this.result = resultInventory;
    }

    /** Returns the container of the inputs. */
    public Container getIngredientsInventory() {
        return inputs;
    }

    /** Returns the container of the result. */
    public Container getResultInventory() {
        return result;
    }

    /** Returns the result. */
    public @Nullable ItemStack getResult() {
        return getItem(inputs.getContainerSize());
    }

    /** Sets the result. */
    public void setResult(@Nullable ItemStack stack) {
        setItem(inputs.getContainerSize(), stack);
    }

    @Override
    public InventoryType getType() {
        return super.getType();
    }

    @Override
    public Container getInventory() {
        return inputs;
    }
}
