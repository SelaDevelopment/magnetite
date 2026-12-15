package dev.magnetite.bridge.inventory;

import org.bukkit.block.Block;
import org.bukkit.inventory.BlockInventoryHolder;
import org.bukkit.inventory.Inventory;

/** Holds the menu of a block that keeps no items. */
final class StationHolder implements BlockInventoryHolder {

    private final Block block;
    private final TypedInventories.Ref shown;

    StationHolder(Block block, TypedInventories.Ref shown) {
        this.block = block;
        this.shown = shown;
    }

    @Override
    public Block getBlock() {
        return block;
    }

    @Override
    public Inventory getInventory() {
        if (shown.view == null) {
            throw new IllegalStateException("The menu is not open yet");
        }
        return shown.view.getTopInventory();
    }
}
