package dev.magnetite.api.tile;

import java.util.List;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;

/** Lattice tile lookup and ownership checks. Callable from any thread. */
public interface TileService {

    /** Returns the tile edge length T in chunks. Default 4. */
    int tileSize();

    /** Returns the halo width M in chunks added around a tile's lease. Default 2. */
    int haloChunks();

    /** Returns the tile at a position. */
    Tile tile(World world, TilePos pos);

    /** Returns the tile containing a location. */
    Tile tileAt(Location location);

    /** Returns the tile that owns an entity, by its last published position. */
    Tile tileOf(Entity entity);

    /** Tells whether the current thread holds a lease covering a location. */
    boolean owns(Location location);

    /** Tells whether the current thread holds a lease covering an entity. */
    boolean owns(Entity entity);

    /** Returns the tiles of a world that were active in the last tick. */
    List<Tile> activeTiles(World world);

    /** Returns the most expensive tiles of all worlds by average MSPT. */
    List<Tile> hottest(int limit);

    /** Returns all quarantined tiles of all worlds. */
    List<Tile> quarantined();
}
