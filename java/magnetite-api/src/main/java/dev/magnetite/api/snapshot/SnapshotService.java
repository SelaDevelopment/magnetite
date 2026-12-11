package dev.magnetite.api.snapshot;

import java.util.List;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import org.bukkit.World;
import org.bukkit.entity.Entity;

/** Thread-safe reads of published state. */
public interface SnapshotService {

    /** Returns the last tick whose P7 Publish completed. */
    long publishedTick();

    /** Copies an entity's published state now. Atomic per entity; never blocks. */
    Optional<EntitySnapshot> entity(Entity entity);

    /** Copies the published state of a loaded entity. */
    Optional<EntitySnapshot> entity(UUID uniqueId);

    /** Copies an online player's published state. */
    Optional<PlayerSnapshot> player(UUID uniqueId);

    /** Copies every online player's published state. */
    List<PlayerSnapshot> players();

    /** Starts a consistent capture of a world. */
    SnapshotRequest request(World world);

    /** Captures a world's state and entities without chunk data. */
    default CompletableFuture<WorldSnapshot> capture(World world) {
        return request(world).submit();
    }
}
