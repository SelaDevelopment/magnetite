package dev.magnetite.api.tile;

import java.util.concurrent.CompletableFuture;
import org.bukkit.World;
import org.bukkit.plugin.Plugin;

/** Handle to one tile of one world. */
public interface Tile {

    /** Returns the world this tile belongs to. */
    World world();

    /** Returns the tile coordinates. */
    TilePos pos();

    /** Returns the checkerboard color, bit 0 the X parity and bit 1 the Z parity. */
    default int color() {
        return pos().color();
    }

    /** Tells whether this tile was ticked in the last tick. */
    boolean isActive();

    /** Tells whether this tile is quarantined, meaning over budget and ticked every other tick. */
    boolean isQuarantined();

    /** Returns the mean time this tile took per tick over the last 100 ticks, in milliseconds. */
    double msptAverage();

    /** Returns the number of loaded chunks this tile owns. */
    int loadedChunkCount();

    /** Returns the number of entities this tile owns, players included. */
    int entityCount();

    /** Returns the number of players this tile owns. */
    int playerCount();

    /** Runs a task in this tile's next P3 under its lease. */
    CompletableFuture<Void> execute(Plugin plugin, Runnable task);
}
