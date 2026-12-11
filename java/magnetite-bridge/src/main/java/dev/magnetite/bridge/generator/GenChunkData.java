package dev.magnetite.bridge.generator;

import org.bukkit.HeightMap;
import org.bukkit.Material;
import org.bukkit.block.Biome;
import org.bukkit.block.data.BlockData;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.material.MaterialData;
import org.jspecify.annotations.Nullable;

/** Chunk data of one plugin terrain step, out of chunk writes ignored and reads give air. */
@SuppressWarnings({"deprecation", "removal"})
final class GenChunkData implements ChunkGenerator.ChunkData {

    private int @Nullable [] states;
    private final int minY;
    private final int maxY;
    private final int[] biomes;
    private final BlockMapper blocks;
    private final BiomeMapper biomeIds;

    /** Creates the data over the states, biomes and mappings of the chunk being generated. */
    GenChunkData(int[] states, int minY, int maxY, int[] biomes, BlockMapper blocks, BiomeMapper biomeIds) {
        this.states = states;
        this.minY = minY;
        this.maxY = maxY;
        this.biomes = biomes;
        this.blocks = blocks;
        this.biomeIds = biomeIds;
    }

    /** Ends access, the step returned. */
    void breakLink() {
        states = null;
    }

    private int[] states() {
        int[] s = states;
        if (s == null) {
            throw new IllegalStateException("Chunk data is no longer valid, the generator step already returned");
        }
        return s;
    }

    private boolean inside(int x, int y, int z) {
        return x == (x & 15) && z == (z & 15) && y >= minY && y < maxY;
    }

    private int index(int x, int y, int z) {
        return ((y - minY) * 16 + z) * 16 + x;
    }

    private void set(int x, int y, int z, int state) {
        int[] s = states();
        if (inside(x, y, z)) {
            s[index(x, y, z)] = state;
        }
    }

    private int get(int x, int y, int z) {
        int[] s = states();
        return inside(x, y, z) ? s[index(x, y, z)] : 0;
    }

    private int stateOf(Material material) {
        int state = blocks.state(material);
        if (state < 0) {
            throw new IllegalArgumentException(material + " is not a block");
        }
        return state;
    }

    @Override
    public int getMinHeight() {
        return minY;
    }

    @Override
    public int getMaxHeight() {
        return maxY;
    }

    @Override
    public Biome getBiome(int x, int y, int z) {
        states();
        int qy = Math.clamp((y - minY) >> 2, 0, Math.max(0, biomes.length / 16 - 1));
        int i = qy * 16 + ((z & 15) >> 2) * 4 + ((x & 15) >> 2);
        Biome b = i < biomes.length ? biomeIds.biome(biomes[i]) : null;
        if (b == null) {
            throw new IllegalStateException("Biome id " + (i < biomes.length ? biomes[i] : -1) + " is unknown");
        }
        return b;
    }

    @Override
    public void setBlock(int x, int y, int z, Material material) {
        set(x, y, z, stateOf(material));
    }

    @Override
    public void setBlock(int x, int y, int z, MaterialData material) {
        setBlock(x, y, z, material.getItemType());
    }

    @Override
    public void setBlock(int x, int y, int z, BlockData blockData) {
        set(x, y, z, blocks.state(blockData));
    }

    @Override
    public void setRegion(int xMin, int yMin, int zMin, int xMax, int yMax, int zMax, Material material) {
        region(xMin, yMin, zMin, xMax, yMax, zMax, stateOf(material));
    }

    @Override
    public void setRegion(int xMin, int yMin, int zMin, int xMax, int yMax, int zMax, MaterialData material) {
        setRegion(xMin, yMin, zMin, xMax, yMax, zMax, material.getItemType());
    }

    @Override
    public void setRegion(int xMin, int yMin, int zMin, int xMax, int yMax, int zMax, BlockData blockData) {
        region(xMin, yMin, zMin, xMax, yMax, zMax, blocks.state(blockData));
    }

    // Fills a box with the maximum corner left out, clamped to the chunk like Paper.
    private void region(int xMin, int yMin, int zMin, int xMax, int yMax, int zMax, int state) {
        int[] s = states();
        if (xMin > 15 || yMin >= maxY || zMin > 15) {
            return;
        }
        int x0 = Math.max(xMin, 0);
        int y0 = Math.max(yMin, minY);
        int z0 = Math.max(zMin, 0);
        int x1 = Math.min(xMax, 16);
        int y1 = Math.min(yMax, maxY);
        int z1 = Math.min(zMax, 16);
        for (int y = y0; y < y1; y++) {
            for (int z = z0; z < z1; z++) {
                for (int x = x0; x < x1; x++) {
                    s[index(x, y, z)] = state;
                }
            }
        }
    }

    @Override
    public Material getType(int x, int y, int z) {
        return blocks.material(get(x, y, z));
    }

    @Override
    public MaterialData getTypeAndData(int x, int y, int z) {
        return new MaterialData(getType(x, y, z));
    }

    @Override
    public BlockData getBlockData(int x, int y, int z) {
        return blocks.data(get(x, y, z));
    }

    @Override
    public byte getData(int x, int y, int z) {
        return 0;
    }

    @Override
    public int getHeight(HeightMap heightMap, int x, int z) {
        int[] s = states();
        if (x != (x & 15) || z != (z & 15)) {
            throw new IllegalArgumentException("Coordinates " + x + " " + z + " are outside the chunk");
        }
        for (int y = maxY - 1; y >= minY; y--) {
            if (blocks.counts(heightMap, s[index(x, y, z)])) {
                return y;
            }
        }
        return minY - 1;
    }
}
