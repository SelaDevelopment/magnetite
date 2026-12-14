package dev.magnetite.bridge.tile;

import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The item a brush finds in suspicious sand or gravel. */
final class BrushableCode implements TileCode {

    private static final String ITEM = "item";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getItem" -> {
                return t.item(ITEM);
            }
            case "setItem" -> {
                t.item(ITEM, (ItemStack) a[0]);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
