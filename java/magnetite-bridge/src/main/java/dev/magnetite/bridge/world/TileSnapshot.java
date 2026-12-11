package dev.magnetite.bridge.world;

import org.bukkit.block.BlockState;
import org.jspecify.annotations.Nullable;

/** The block entity data a block state snapshot holds, with what plugins changed on it. */
public record TileSnapshot(String kind, byte[] nbt, int state) {

    /** Returns the snapshot of a block state. */
    public static @Nullable TileSnapshot of(BlockState state) {
        return MagnetiteBlockState.snapshot(state);
    }
}
