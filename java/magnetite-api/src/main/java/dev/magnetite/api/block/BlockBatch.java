package dev.magnetite.api.block;

import java.util.concurrent.CompletableFuture;
import org.bukkit.World;
import org.bukkit.block.data.BlockData;

/** A bulk block edit that lands in P5 Commit as whole sections. Built on one thread and used once. */
public interface BlockBatch {

    /** Returns the world the batch edits. */
    World world();

    /** Sets one block. */
    BlockBatch set(int x, int y, int z, BlockData data);

    /** Fills an inclusive box with corners in any order. The box may be of any size. */
    BlockBatch fill(int x1, int y1, int z1, int x2, int y2, int z2, BlockData data);

    /** Chooses whether neighbors get block updates. */
    BlockBatch physics(boolean physics);

    /** Chooses when changed blocks are relit. */
    BlockBatch lighting(LightingMode mode);

    /** Returns the number of block writes buffered so far. */
    long size();

    /** Submits the batch for the next P5 Commit. The future completes on the Server thread. */
    CompletableFuture<BatchResult> apply();
}
