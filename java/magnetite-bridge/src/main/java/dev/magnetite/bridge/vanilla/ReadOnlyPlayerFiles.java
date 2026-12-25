package dev.magnetite.bridge.vanilla;

import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.storage.PlayerDataStorage;

/** Player files of a server that does not save player data. */
final class ReadOnlyPlayerFiles extends PlayerDataStorage {

    // Never runs.
    private ReadOnlyPlayerFiles() {
        super(null, null);
        throw new IllegalStateException();
    }

    @Override
    public void save(Player player) {
        // The settings keep the file as it is.
    }
}
