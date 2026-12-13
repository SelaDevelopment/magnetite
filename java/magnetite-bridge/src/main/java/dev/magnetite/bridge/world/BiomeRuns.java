package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Wire;
import java.util.Arrays;

/** Block biomes of a chunk column as runs of one biome in block order, the shape Rust sends them in. */
public final class BiomeRuns {

    private final int minY;
    private final int height;
    // The block index after each run and the biome id of each run.
    private final int[] ends;
    private final int[] ids;

    private BiomeRuns(int minY, int height, int[] ends, int[] ids) {
        this.minY = minY;
        this.height = height;
        this.ends = ends;
        this.ids = ids;
    }

    /** Reads the lowest y, the height and the runs. */
    public static BiomeRuns read(Wire.Reader in) {
        int minY = in.i32();
        int height = in.i32();
        int n = in.i32();
        int total = Math.max(0, height) * 256;
        int[] ends = new int[Math.max(0, n)];
        int[] ids = new int[ends.length];
        int at = 0;
        for (int i = 0; i < ends.length; i++) {
            at += in.i32();
            ends[i] = at;
            ids[i] = in.i32();
        }
        if (at != total) {
            throw new IllegalStateException("Biome runs cover " + at + " of " + total + " blocks");
        }
        return new BiomeRuns(minY, height, ends, ids);
    }

    /** Returns a column of one biome. */
    public static BiomeRuns uniform(int minY, int height, int id) {
        return new BiomeRuns(minY, height, new int[] {Math.max(1, height * 256)}, new int[] {id});
    }

    /** Index of a block in block order, y then z then x from the lowest. */
    public static int index(int minY, int x, int y, int z) {
        return ((y - minY) * 16 + (z & 15)) * 16 + (x & 15);
    }

    public int minY() {
        return minY;
    }

    public int height() {
        return height;
    }

    /** Returns the biome id of a block, y clamped to the column like vanilla. */
    public int get(int x, int y, int z) {
        int i = index(minY, x, Math.clamp(y, minY, minY + height - 1), z);
        int at = Arrays.binarySearch(ends, i + 1);
        return ids[at >= 0 ? at : -at - 1];
    }

    /** Tells whether some block has the biome. */
    public boolean contains(int id) {
        for (int b : ids) {
            if (b == id) {
                return true;
            }
        }
        return false;
    }

    /** Returns the biome id of every block in block order. */
    public int[] decode() {
        int[] out = new int[height * 256];
        int from = 0;
        for (int i = 0; i < ends.length; i++) {
            Arrays.fill(out, from, ends[i], ids[i]);
            from = ends[i];
        }
        return out;
    }

    /** Writes the run count and the runs of biome ids given in block order. */
    public static void write(Wire.Writer w, int[] blocks) {
        int n = 0;
        for (int i = 0; i < blocks.length; i++) {
            if (i == 0 || blocks[i] != blocks[i - 1]) {
                n++;
            }
        }
        w.i32(n);
        int start = 0;
        for (int i = 1; i <= blocks.length; i++) {
            if (i == blocks.length || blocks[i] != blocks[i - 1]) {
                w.i32(i - start).i32(blocks[start]);
                start = i;
            }
        }
    }
}
