package dev.magnetite.bridge.generator;

import java.util.function.Supplier;
import org.jspecify.annotations.Nullable;

/** Block biomes of the chunk a terrain step runs on, one per block, read from Rust when first used. */
final class BiomeColumn {

    private final int minY;
    private final int height;
    private @Nullable Supplier<int[]> source;
    private int @Nullable [] ids;
    private boolean changed;

    /** Creates a column whose ids the source gives in block order, y then z then x from the lowest. */
    BiomeColumn(int minY, int height, Supplier<int[]> source) {
        this.minY = minY;
        this.height = height;
        this.source = source;
    }

    /** Creates a column over ids already read. */
    static BiomeColumn of(int minY, int[] ids) {
        return new BiomeColumn(minY, ids.length / 256, () -> ids);
    }

    int minY() {
        return minY;
    }

    /** Returns the ids, reading them on first use. */
    synchronized int[] ids() {
        int[] b = ids;
        if (b == null) {
            Supplier<int[]> s = source;
            b = s == null ? null : s.get();
            if (b == null || b.length != height * 256) {
                throw new IllegalStateException("The biomes of the chunk could not be read");
            }
            ids = b;
            source = null;
        }
        return b;
    }

    /** Tells whether the plugin set a biome. */
    boolean changed() {
        return changed;
    }

    // Like vanilla, y outside the column reads and writes the nearest block of it.
    private int index(int x, int y, int z) {
        int cy = Math.clamp(y, minY, minY + height - 1) - minY;
        return (cy * 16 + (z & 15)) * 16 + (x & 15);
    }

    /** Returns the biome id of a block. */
    int get(int x, int y, int z) {
        return ids()[index(x, y, z)];
    }

    /** Sets the biome id of a block. */
    synchronized void set(int x, int y, int z, int id) {
        int[] b = ids();
        int i = index(x, y, z);
        if (b[i] != id) {
            b[i] = id;
            changed = true;
        }
    }
}
