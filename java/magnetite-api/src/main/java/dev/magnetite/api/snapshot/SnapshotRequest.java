package dev.magnetite.api.snapshot;

import java.util.concurrent.CompletableFuture;

/** Builder for a world snapshot. Not thread-safe; submit once. */
public interface SnapshotRequest {

    /** Includes or skips entities and players. Included by default. */
    SnapshotRequest entities(boolean include);

    /** Adds one chunk. Unloaded chunks are skipped, never loaded. */
    SnapshotRequest chunk(int chunkX, int chunkZ);

    /** Adds an inclusive rectangle of chunks. Unloaded chunks are skipped, never loaded. */
    SnapshotRequest chunks(int minChunkX, int minChunkZ, int maxChunkX, int maxChunkZ);

    /** Queues the capture for the next P7 Publish, which pays the copy cost. */
    CompletableFuture<WorldSnapshot> submit();
}
