package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.registry.GameData;
import dev.magnetite.bridge.registry.Unimplemented;
import java.util.Arrays;
import net.kyori.adventure.key.Key;
import org.bukkit.ChunkSnapshot;
import org.bukkit.HeightMap;
import org.bukkit.Material;
import org.bukkit.block.Biome;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** Blocks, light, heightmap and biomes of a chunk copied at once, thread safe like Craft. */
@SuppressWarnings({"deprecation", "removal"})
final class MagnetiteChunkSnapshot implements ChunkSnapshot {

    private static final int SECTION = 4096;
    private static final int LAYER = 2048;

    private final String worldName;
    private final Key worldKey;
    private final int x;
    private final int z;
    private final int minY;
    private final int sections;
    private final int[] states;
    private final byte[][] light;
    private final int @Nullable [] heights;
    private final int @Nullable [] biomes;
    private final long captured;

    private MagnetiteChunkSnapshot(MagnetiteWorld world, int x, int z, int[] states, byte[][] light,
            int @Nullable [] heights, int @Nullable [] biomes) {
        this.worldName = world.getName();
        this.worldKey = world.getKey();
        this.x = x;
        this.z = z;
        this.minY = world.getMinHeight();
        this.sections = (world.getMaxHeight() - minY) >> 4;
        this.states = states;
        this.light = light;
        this.heights = heights;
        this.biomes = biomes;
        this.captured = world.getFullTime();
    }

    /** Copies a chunk, reading blocks in one bulk call like CraftChunk getChunkSnapshot. */
    static MagnetiteChunkSnapshot of(MagnetiteWorld world, int x, int z, boolean maxBlockY, boolean biome,
            boolean light) {
        int minY = world.getMinHeight();
        int sections = (world.getMaxHeight() - minY) >> 4;
        int blocks = sections * SECTION;
        int[] positions = new int[blocks * 3];
        for (int i = 0; i < blocks; i++) {
            positions[i * 3] = (x << 4) | (i & 15);
            positions[i * 3 + 1] = minY + (i >> 8);
            positions[i * 3 + 2] = (z << 4) | ((i >> 4) & 15);
        }
        int[] states = world.blockStates(positions);
        byte[][] layers = light ? WorldData.sectionLight(world, x, z) : null;
        if (layers == null || layers.length < sections * 2) {
            layers = new byte[sections * 2][];
        }
        int[] heights = null;
        if (maxBlockY) {
            int[][] maps = WorldData.heightmaps(world, x, z);
            heights = new int[256];
            if (maps != null) {
                heights = maps[2];
            } else {
                for (int c = 0; c < 256; c++) {
                    int top = world.getHighestBlockYAt((x << 4) | (c & 15), (z << 4) | (c >> 4),
                            HeightMap.MOTION_BLOCKING);
                    heights[c] = top + 1 - minY;
                }
            }
        }
        int[] cells = null;
        if (biome) {
            int n = sections * WorldData.CELLS;
            int[] at = new int[n * 3];
            for (int i = 0; i < n; i++) {
                int c = i % WorldData.CELLS;
                at[i * 3] = (x << 4) | ((c & 3) << 2);
                at[i * 3 + 1] = minY + ((i / WorldData.CELLS) << 4) + ((c >> 4) << 2);
                at[i * 3 + 2] = (z << 4) | (((c >> 2) & 3) << 2);
            }
            cells = WorldData.biomeIds(world, at);
        }
        return new MagnetiteChunkSnapshot(world, x, z, states, layers, heights, cells);
    }

    /** Makes the snapshot of an empty chunk like CraftChunk, air under full sky light. */
    static MagnetiteChunkSnapshot empty(MagnetiteWorld world, int x, int z, boolean biome) {
        int sections = (world.getMaxHeight() - world.getMinHeight()) >> 4;
        byte[][] layers = new byte[sections * 2][];
        for (int i = 0; i < sections; i++) {
            byte[] sky = new byte[LAYER];
            Arrays.fill(sky, (byte) 0xFF);
            layers[i * 2] = sky;
            layers[i * 2 + 1] = new byte[LAYER];
        }
        int[] cells = null;
        if (biome) {
            cells = new int[sections * WorldData.CELLS];
            Arrays.fill(cells, WorldData.biomeId(Biome.PLAINS));
        }
        return new MagnetiteChunkSnapshot(world, x, z, new int[sections * SECTION], layers, new int[256], cells);
    }

    private void check(int bx, int by, int bz) {
        Preconditions.checkArgument(bx >= 0 && bx < 16 && bz >= 0 && bz < 16, "x and z must be 0 to 15");
        Preconditions.checkArgument(by >= minY && by < minY + (sections << 4), "y %s is outside the world", by);
    }

    private int state(int bx, int by, int bz) {
        check(bx, by, bz);
        return states[((by - minY) << 8) | (bz << 4) | bx];
    }

    // One nibble of a light layer, in the vanilla index order of y, then z, then x.
    private int nibble(int layer, int bx, int by, int bz) {
        check(bx, by, bz);
        byte[] data = light[((by - minY) >> 4) * 2 + layer];
        if (data == null || data.length < LAYER) {
            return 0;
        }
        int i = ((by & 15) << 8) | (bz << 4) | bx;
        return (data[i >> 1] >> ((i & 1) << 2)) & 15;
    }

    @Override
    public int getX() {
        return x;
    }

    @Override
    public int getZ() {
        return z;
    }

    @Override
    public String getWorldName() {
        return worldName;
    }

    @Override
    public Key getWorldKey() {
        return worldKey;
    }

    @Override
    public Material getBlockType(int bx, int by, int bz) {
        int state = state(bx, by, bz);
        return state < 0 ? Material.AIR : GameData.get().blockMaterial(state);
    }

    @Override
    public BlockData getBlockData(int bx, int by, int bz) {
        int state = state(bx, by, bz);
        BlockData data = state < 0 ? null : StateBlockData.ofState(state);
        return data != null ? data : MaterialBlockData.of(getBlockType(bx, by, bz));
    }

    // Legacy data values have no meaning for modern block states.
    @Override
    public int getData(int bx, int by, int bz) {
        check(bx, by, bz);
        return 0;
    }

    @Override
    public int getBlockSkyLight(int bx, int by, int bz) {
        return nibble(0, bx, by, bz);
    }

    @Override
    public int getBlockEmittedLight(int bx, int by, int bz) {
        return nibble(1, bx, by, bz);
    }

    // Like CraftChunkSnapshot, the first free y of the motion blocking heightmap.
    @Override
    public int getHighestBlockYAt(int bx, int bz) {
        int[] h = heights;
        Preconditions.checkState(h != null, "ChunkSnapshot created without height map");
        check(bx, minY, bz);
        return minY + h[(bz << 4) | bx];
    }

    @Override
    public Biome getBiome(int bx, int bz) {
        return getBiome(bx, 0, bz);
    }

    @Override
    public Biome getBiome(int bx, int by, int bz) {
        int[] cells = biomes;
        Preconditions.checkState(cells != null, "ChunkSnapshot created without biome");
        check(bx, by, bz);
        int c = (((by & 15) >> 2) << 4) | ((bz >> 2) << 2) | (bx >> 2);
        Biome biome = WorldData.biome(cells[((by - minY) >> 4) * WorldData.CELLS + c]);
        return biome != null ? biome : Biome.PLAINS;
    }

    @Override
    public double getRawBiomeTemperature(int bx, int bz) {
        return getRawBiomeTemperature(bx, 0, bz);
    }

    @Override
    public double getRawBiomeTemperature(int bx, int by, int bz) {
        throw Unimplemented.of("ChunkSnapshot.getRawBiomeTemperature");
    }

    @Override
    public long getCaptureFullTime() {
        return captured;
    }

    @Override
    public boolean isSectionEmpty(int sy) {
        Preconditions.checkArgument(sy >= 0 && sy < sections, "section %s is outside the world", sy);
        GameData data = GameData.get();
        for (int i = sy * SECTION, end = i + SECTION; i < end; i++) {
            if (states[i] >= 0 && !data.blockMaterial(states[i]).isAir()) {
                return false;
            }
        }
        return true;
    }

    @Override
    public boolean contains(BlockData block) {
        int want = StateBlockData.stateOf(block);
        for (int state : states) {
            if (state == want) {
                return true;
            }
        }
        return false;
    }

    @Override
    public boolean contains(Biome biome) {
        int[] cells = biomes;
        Preconditions.checkState(cells != null, "ChunkSnapshot created without biome");
        int want = WorldData.biomeId(biome);
        if (want < 0) {
            return false;
        }
        for (int id : cells) {
            if (id == want) {
                return true;
            }
        }
        return false;
    }
}
