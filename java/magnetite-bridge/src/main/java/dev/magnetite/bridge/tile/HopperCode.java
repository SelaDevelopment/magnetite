package dev.magnetite.bridge.tile;

import com.google.common.base.Preconditions;
import org.jspecify.annotations.Nullable;

/** The ticks a hopper waits before it moves the next item. */
final class HopperCode implements TileCode {

    private static final String COOLDOWN = "TransferCooldown";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getTransferCooldown" -> {
                return t.number(COOLDOWN, -1);
            }
            case "setTransferCooldown" -> {
                Preconditions.checkArgument((Integer) a[0] >= 0, "Hopper transfer cooldown cannot be negative (%s)",
                        a[0]);
                t.put(COOLDOWN, a[0]);
                return null;
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }
}
