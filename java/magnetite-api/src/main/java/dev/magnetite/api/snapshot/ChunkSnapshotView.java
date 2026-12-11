package dev.magnetite.api.snapshot;

import java.util.UUID;
import org.bukkit.ChunkSnapshot;

/** An immutable chunk copied in P7 Publish, usable as a Bukkit chunk snapshot with extras. */
public interface ChunkSnapshotView extends ChunkSnapshot {

    /** Returns the tick this copy reflects. */
    long tick();

    /** Returns the UUID of the world the chunk belongs to. */
    UUID worldId();

    /** Returns the lowest block Y of the world, inclusive. */
    int minHeight();

    /** Returns the height limit of the world, exclusive. */
    int maxHeight();
}
