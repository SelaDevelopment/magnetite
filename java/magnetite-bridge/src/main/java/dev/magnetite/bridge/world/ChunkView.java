package dev.magnetite.bridge.world;

import dev.magnetite.api.snapshot.ChunkSnapshotView;
import dev.magnetite.bridge.Wire;
import java.util.Arrays;
import java.util.UUID;
import java.util.function.IntUnaryOperator;

/** A chunk Rust copied at the end of a tick. */
public final class ChunkView extends MagnetiteChunkSnapshot implements ChunkSnapshotView {

    private static final int LAYER = 2048;
    private static final int COLUMNS = 256;

    // Light layers that hold the same byte everywhere.
    private static final byte[][] EVEN = new byte[256][];

    private final long tick;
    private final UUID worldId;
    private final int maxHeight;

    private ChunkView(MagnetiteWorld world, long tick, Copy copy) {
        super(world, copy);
        this.tick = tick;
        this.worldId = world.getUID();
        this.maxHeight = copy.minY() + copy.sections() * 16;
    }

    /** Reads a chunk. */
    public static ChunkView read(MagnetiteWorld world, long tick, long fullTime, Wire.Reader in) {
        int x = in.i32();
        int z = in.i32();
        int sections = in.i32();
        Column blocks = new Column(sections);
        for (int i = 0; i < sections; i++) {
            blocks.bits[i] = in.i32();
            blocks.palettes[i] = new int[in.i32()];
            Arrays.setAll(blocks.palettes[i], k -> in.i32());
            blocks.words[i] = new long[in.i32()];
            Arrays.setAll(blocks.words[i], k -> in.i64());
        }
        byte[][] light = new byte[sections * 2][];
        for (int i = 0; i < light.length; i++) {
            byte[] layer = in.bytes();
            light[i] = layer.length == 1 ? even(layer[0]) : layer;
        }
        int[] heights = new int[COLUMNS];
        Arrays.setAll(heights, k -> in.i32());
        BiomeRuns biomes = BiomeRuns.read(in);
        return new ChunkView(world, tick,
                new Copy(x, z, biomes.minY(), sections, blocks, light, heights, biomes, fullTime));
    }

    private static byte[] even(byte value) {
        int at = value & 0xFF;
        byte[] known = EVEN[at];
        if (known == null) {
            known = new byte[LAYER];
            Arrays.fill(known, value);
            EVEN[at] = known;
        }
        return known;
    }

    // Packed block states like the ones Rust keeps.
    private static final class Column implements IntUnaryOperator {
        private final int[] bits;
        private final int[][] palettes;
        private final long[][] words;

        Column(int sections) {
            this.bits = new int[sections];
            this.palettes = new int[sections][];
            this.words = new long[sections][];
        }

        @Override
        public int applyAsInt(int index) {
            int section = index >> 12;
            int size = bits[section];
            int[] palette = palettes[section];
            if (size == 0) {
                return palette[0];
            }
            int cell = index & 4095;
            int each = Long.SIZE / size;
            int value = (int) (words[section][cell / each] >>> (cell % each * size)) & ((1 << size) - 1);
            // Sections with very many states have no palette.
            return palette.length == 0 ? value : palette[value];
        }
    }

    @Override
    public long tick() {
        return tick;
    }

    @Override
    public UUID worldId() {
        return worldId;
    }

    @Override
    public int minHeight() {
        return maxHeight - sections() * 16;
    }

    @Override
    public int maxHeight() {
        return maxHeight;
    }
}
