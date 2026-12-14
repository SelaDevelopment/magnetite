package dev.magnetite.bridge.tile;

import org.bukkit.DyeColor;
import org.jspecify.annotations.Nullable;

/** The colour of a shulker box, which its block decides. */
final class ShulkerCode implements TileCode {

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        return name.equals("getColor") ? dye(t.path(), "_shulker_box") : TileTypes.UNHANDLED;
    }

    /** Returns the dye a block path starts with, or null for a path without one. */
    static @Nullable DyeColor dye(String path, String rest) {
        for (DyeColor dye : DyeColor.values()) {
            if (path.equalsIgnoreCase(dye.name() + rest)) {
                return dye;
            }
        }
        return null;
    }
}
