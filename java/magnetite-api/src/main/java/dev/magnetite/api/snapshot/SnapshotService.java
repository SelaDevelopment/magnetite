package dev.magnetite.api.snapshot;

import java.util.List;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import org.bukkit.World;
import org.bukkit.entity.Entity;

/** Thread-safe reads of published state. The first question may wait for the tick in progress. */
public interface SnapshotService {

    /** Returns the last tick whose P7 Publish completed. */
    long publishedTick();

    /** Returns an entity as of the last published tick. */
    Optional<EntitySnapshot> entity(Entity entity);

    /** Returns a loaded entity as of the last published tick. */
    Optional<EntitySnapshot> entity(UUID uniqueId);

    /** Returns an online player as of the last published tick. */
    Optional<PlayerSnapshot> player(UUID uniqueId);

    /** Returns every online player as of the last published tick. */
    List<PlayerSnapshot> players();

    /** Starts a consistent capture of a world. */
    SnapshotRequest request(World world);

    /** Captures a world's state and entities without chunk data. */
    default CompletableFuture<WorldSnapshot> capture(World world) {
        return request(world).submit();
    }
}
