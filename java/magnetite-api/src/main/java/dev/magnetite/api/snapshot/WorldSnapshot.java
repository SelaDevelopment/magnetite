package dev.magnetite.api.snapshot;

import java.util.Collection;
import java.util.List;
import java.util.Optional;
import java.util.UUID;
import org.bukkit.util.BoundingBox;

/** A world as of the end of one tick. Immutable; every part shares that tick. */
public interface WorldSnapshot {

    /** Returns the tick this snapshot reflects. */
    long tick();

    /** Returns the UUID of the captured world. */
    UUID worldId();

    /** Returns the world name Bukkit reports. */
    String worldName();

    /** Returns the absolute world time, as Bukkit reports full time. */
    long fullTime();

    /** Returns the time of day in ticks, from 0 to 23999. */
    long time();

    /** Tells whether it was raining or snowing. */
    boolean hasStorm();

    /** Tells whether it was thundering. */
    boolean isThundering();

    /** Returns all captured entities, players included. */
    List<EntitySnapshot> entities();

    /** Returns the captured players, a subset of the entities. */
    List<PlayerSnapshot> players();

    /** Finds a captured entity by UUID, empty when it was not captured. */
    Optional<EntitySnapshot> entity(UUID uniqueId);

    /** Returns captured entities whose position lies inside a box. */
    List<EntitySnapshot> entitiesIn(BoundingBox box);

    /** Returns the captured chunk at the chunk coordinates, empty when it was not captured. */
    Optional<ChunkSnapshotView> chunk(int chunkX, int chunkZ);

    /** Returns all captured chunks. */
    Collection<ChunkSnapshotView> chunks();
}
