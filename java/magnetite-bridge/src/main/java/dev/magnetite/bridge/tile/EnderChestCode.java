package dev.magnetite.bridge.tile;

import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** Whether a block above keeps an ender chest shut. */
final class EnderChestCode implements TileCode {

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        if (!name.equals("isBlocked")) {
            return TileTypes.UNHANDLED;
        }
        World world = t.world();
        return t.placed() && t.live() >= 0 && world != null
                && world.getType(t.x(), t.y() + 1, t.z()).isOccluding();
    }
}
