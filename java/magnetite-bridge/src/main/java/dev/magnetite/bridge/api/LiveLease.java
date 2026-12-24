package dev.magnetite.bridge.api;

import dev.magnetite.api.threading.Lease;
import dev.magnetite.api.threading.TickPhase;
import dev.magnetite.api.tile.TilePos;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** What the Server thread may touch while one listener or task runs. */
record LiveLease(Threads threads, World world, TickPhase phase, @Nullable TilePos tile, boolean isLent, long tick,
        long turn) implements Lease {

    // The last chunk a world has.
    private static final int EDGE = 30_000_000 >> 4;
    private static final int REACH = Tiles.SIZE + Tiles.HALO - 1;

    @Override
    public boolean isWholeWorld() {
        return tile == null;
    }

    @Override
    public boolean isValid() {
        return equals(threads.lease());
    }

    @Override
    public int minChunkX() {
        return tile == null ? -EDGE : tile.minChunkX(Tiles.SIZE) - Tiles.HALO;
    }

    @Override
    public int minChunkZ() {
        return tile == null ? -EDGE : tile.minChunkZ(Tiles.SIZE) - Tiles.HALO;
    }

    @Override
    public int maxChunkX() {
        return tile == null ? EDGE : tile.minChunkX(Tiles.SIZE) + REACH;
    }

    @Override
    public int maxChunkZ() {
        return tile == null ? EDGE : tile.minChunkZ(Tiles.SIZE) + REACH;
    }
}
