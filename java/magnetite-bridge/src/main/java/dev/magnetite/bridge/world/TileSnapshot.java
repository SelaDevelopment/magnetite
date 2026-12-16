package dev.magnetite.bridge.world;

import org.bukkit.Bukkit;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** The block entity data a block state snapshot holds. */
public record TileSnapshot(String kind, byte[] nbt, int state) {

    /** Creates a state of no placed block with saved data. */
    public static BlockState unplaced(BlockData data, @Nullable String kind, byte @Nullable [] nbt) {
        return MagnetiteBlockState.unplaced((MagnetiteWorld) Bukkit.getWorlds().getFirst(), 0, 0, 0, data, kind, nbt);
    }

    /** Returns the snapshot of a block state. */
    public static @Nullable TileSnapshot of(BlockState state) {
        return MagnetiteBlockState.snapshot(state);
    }
}
