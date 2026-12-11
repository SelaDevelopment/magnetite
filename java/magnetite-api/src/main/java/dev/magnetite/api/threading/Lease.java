package dev.magnetite.api.threading;

import dev.magnetite.api.tile.TilePos;
import org.bukkit.Location;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** Live write access to part of one world for the current sub-step. */
public interface Lease {

    /** Returns the world this lease writes to. */
    World world();

    /** Returns the phase this lease was issued for. */
    TickPhase phase();

    /** Returns the tile this lease belongs to. */
    @Nullable TilePos tile();

    /** Tells whether this lease covers the whole world. */
    boolean isWholeWorld();

    /** Tells whether the Server thread is borrowing this lease from a blocked tile worker. */
    boolean isLent();

    /** Tells whether this lease is still usable on the current thread. */
    boolean isValid();

    /** Returns the lowest leased chunk X, halo included. */
    int minChunkX();

    /** Returns the lowest leased chunk Z, halo included. */
    int minChunkZ();

    /** Returns the highest leased chunk X, halo included. */
    int maxChunkX();

    /** Returns the highest leased chunk Z, halo included. */
    int maxChunkZ();

    /** Tells whether a chunk of the leased world is inside this lease. */
    default boolean containsChunk(int chunkX, int chunkZ) {
        return chunkX >= minChunkX() && chunkX <= maxChunkX()
                && chunkZ >= minChunkZ() && chunkZ <= maxChunkZ();
    }

    /** Tells whether a location is inside this lease. */
    default boolean contains(Location location) {
        return world().equals(location.getWorld())
                && containsChunk(location.getBlockX() >> 4, location.getBlockZ() >> 4);
    }
}
