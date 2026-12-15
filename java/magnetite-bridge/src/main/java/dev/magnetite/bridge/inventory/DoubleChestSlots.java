package dev.magnetite.bridge.inventory;

import org.bukkit.Location;
import org.bukkit.block.Block;
import org.bukkit.block.DoubleChest;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.DoubleChestInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;

/** The inventory of a chest that two blocks form. */
final class DoubleChestSlots extends MagnetiteInventory implements DoubleChestInventory {

    private final Inventory first;
    private final Inventory second;

    DoubleChestSlots(SlotStore store, Block first, Block second) {
        super(first, InventoryType.CHEST, store);
        this.first = BlockInventories.half(first, false);
        this.second = BlockInventories.half(second, true);
    }

    @Override
    public Inventory getLeftSide() {
        return first;
    }

    @Override
    public Inventory getRightSide() {
        return second;
    }

    @Override
    public DoubleChest getHolder() {
        return new DoubleChest(this);
    }

    @Override
    public InventoryHolder getHolder(boolean useSnapshot) {
        return getHolder();
    }

    @Override
    public Location getLocation() {
        Location one = first.getLocation();
        Location two = second.getLocation();
        if (one == null || two == null) {
            throw new IllegalStateException("A chest half has no place");
        }
        return one.add(two).multiply(0.5);
    }
}
