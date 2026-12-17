package dev.magnetite.bridge.world;

import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.block.BlockState;

/** States of blocks the test server has no data for. */
public final class LooseStates {

    private LooseStates() {
    }

    /** Makes the state of a block that is not in a world. */
    public static BlockState of(Material block) {
        return MagnetiteBlockState.detached((MagnetiteWorld) Bukkit.getWorlds().getFirst(),
                MaterialBlockData.of(block));
    }
}
