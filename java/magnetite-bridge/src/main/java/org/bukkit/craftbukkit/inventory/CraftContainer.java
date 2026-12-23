// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import net.minecraft.world.inventory.MenuType;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;

/** Finds the Minecraft menu that shows an inventory. */
public final class CraftContainer {

    private static final int ROW = 9;

    private CraftContainer() {
    }

    /** Returns the menu type of an inventory. */
    public static MenuType<?> getNotchInventoryType(Inventory inventory) {
        InventoryType type = inventory.getType();
        return switch (type) {
            case PLAYER, CHEST, ENDER_CHEST, BARREL -> rows(inventory.getSize());
            default -> {
                org.bukkit.inventory.MenuType menu = type.getMenuType();
                if (menu == null) {
                    throw new IllegalArgumentException("No menu shows inventories of the type " + type);
                }
                yield CraftMenuType.bukkitToMinecraft(menu);
            }
        };
    }

    private static MenuType<?> rows(int size) {
        return switch (Math.ceilDiv(size, ROW)) {
            case 1 -> MenuType.GENERIC_9x1;
            case 2 -> MenuType.GENERIC_9x2;
            case 3 -> MenuType.GENERIC_9x3;
            case 4 -> MenuType.GENERIC_9x4;
            case 5 -> MenuType.GENERIC_9x5;
            case 6 -> MenuType.GENERIC_9x6;
            default -> throw new IllegalArgumentException("No menu has " + size + " slots");
        };
    }
}
