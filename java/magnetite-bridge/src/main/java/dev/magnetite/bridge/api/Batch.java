package dev.magnetite.bridge.api;

import dev.magnetite.api.block.BatchResult;
import dev.magnetite.api.block.BlockBatch;
import dev.magnetite.api.block.LightingMode;
import dev.magnetite.bridge.world.MagnetiteWorld;
import dev.magnetite.bridge.world.StateBlockData;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.concurrent.CompletableFuture;
import org.bukkit.World;
import org.bukkit.block.data.BlockData;

/** Block writes a plugin collects for Rust. */
final class Batch implements BlockBatch {

    // The farthest block a world has.
    private static final int REACH = 30_000_000;

    private final MagnetiteWorld world;
    private final int minY;
    private final int maxY;
    // A block is its state and position. A box is its flipped state and two corners.
    private int[] words = new int[64];
    private int used;
    private long size;
    private boolean physics;
    private LightingMode lighting = LightingMode.DEFERRED;
    private boolean applied;

    Batch(World world) {
        if (!(world instanceof MagnetiteWorld known)) {
            throw new IllegalArgumentException("Not a world of this server");
        }
        this.world = known;
        this.minY = known.getMinHeight();
        this.maxY = known.getMaxHeight();
    }

    @Override
    public World world() {
        return world;
    }

    private void open() {
        if (applied) {
            throw new IllegalStateException("The block batch was already applied");
        }
    }

    private void check(int x, int y, int z) {
        if (y < minY || y >= maxY || Math.abs((long) x) > REACH || Math.abs((long) z) > REACH) {
            throw new IllegalArgumentException("The block " + x + " " + y + " " + z + " is outside the world");
        }
    }

    private void add(int... more) {
        if (used + more.length > words.length) {
            words = Arrays.copyOf(words, Math.max(words.length * 2, used + more.length));
        }
        System.arraycopy(more, 0, words, used, more.length);
        used += more.length;
    }

    @Override
    public BlockBatch set(int x, int y, int z, BlockData data) {
        open();
        check(x, y, z);
        add(StateBlockData.stateOf(data), x, y, z);
        size++;
        return this;
    }

    @Override
    public BlockBatch fill(int x1, int y1, int z1, int x2, int y2, int z2, BlockData data) {
        open();
        check(x1, y1, z1);
        check(x2, y2, z2);
        add(~StateBlockData.stateOf(data), x1, y1, z1, x2, y2, z2);
        size += (Math.abs((long) x1 - x2) + 1) * (Math.abs((long) y1 - y2) + 1) * (Math.abs((long) z1 - z2) + 1);
        return this;
    }

    @Override
    public BlockBatch physics(boolean physics) {
        open();
        this.physics = physics;
        return this;
    }

    @Override
    public BlockBatch lighting(LightingMode mode) {
        open();
        this.lighting = mode;
        return this;
    }

    @Override
    public long size() {
        return size;
    }

    @Override
    public CompletableFuture<BatchResult> apply() {
        open();
        applied = true;
        ByteBuffer out = ByteBuffer.allocate(Math.multiplyExact(used, Integer.BYTES)).order(ByteOrder.LITTLE_ENDIAN);
        out.asIntBuffer().put(words, 0, used);
        words = new int[0];
        int light = switch (lighting) {
            case IMMEDIATE -> 0;
            case DEFERRED -> 1;
            case NONE -> 2;
        };
        return BlockBatches.submit(world.rustId(), physics ? 1 : 0, light, out.array());
    }
}
