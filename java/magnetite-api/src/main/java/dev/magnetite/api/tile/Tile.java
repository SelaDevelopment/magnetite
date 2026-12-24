package dev.magnetite.api.tile;

import java.util.concurrent.CompletableFuture;
import org.bukkit.World;
import org.bukkit.plugin.Plugin;

/** Handle to one tile of one world. Every question reads the current state. Callable from any thread. */
public interface Tile {

    /** Returns the world this tile belongs to. */
    World world();

    /** Returns the tile coordinates. */
    TilePos pos();

    /** Returns the checkerboard color. */
    default int color() {
        return pos().color();
    }

    /** Tells whether this tile was ticked in the last tick. */
    boolean isActive();

    /** Returns the mean milliseconds this tile took per tick over the last 100 ticks. The first question starts to measure. */
    double msptAverage();

    /** Returns the number of loaded chunks this tile owns. */
    int loadedChunkCount();

    /** Returns the number of entities this tile owns without its players. */
    int entityCount();

    /** Returns the number of players this tile owns. */
    int playerCount();

    /** Runs a task on the Server thread at the start of the next P3. No tile ticks while it runs. */
    CompletableFuture<Void> execute(Plugin plugin, Runnable task);
}
