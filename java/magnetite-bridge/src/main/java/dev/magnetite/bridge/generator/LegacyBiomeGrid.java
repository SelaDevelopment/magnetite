package dev.magnetite.bridge.generator;

import org.bukkit.block.Biome;
import org.bukkit.generator.ChunkGenerator;
import org.jspecify.annotations.Nullable;

/** The biomes of a chunk for the old whole chunk generator call, one biome per quart cell. */
@SuppressWarnings({"deprecation", "removal"})
final class LegacyBiomeGrid implements ChunkGenerator.BiomeGrid {

    private int @Nullable [] biomes;
    private final int minY;
    private final int maxY;
    private final BiomeMapper ids;
    private boolean changed;

    LegacyBiomeGrid(int[] biomes, int minY, int maxY, BiomeMapper ids) {
        this.biomes = biomes;
        this.minY = minY;
        this.maxY = maxY;
        this.ids = ids;
    }

    /** Tells whether the plugin set a biome. */
    boolean changed() {
        return changed;
    }

    /** Ends access, the call returned. */
    void breakLink() {
        biomes = null;
    }

    private int[] biomes() {
        int[] b = biomes;
        if (b == null) {
            throw new IllegalStateException("Biome grid is no longer valid");
        }
        return b;
    }

    private static int index(int[] b, int minY, int x, int y, int z) {
        int qy = Math.clamp((y - minY) >> 2, 0, Math.max(0, b.length / 16 - 1));
        return qy * 16 + ((z & 15) >> 2) * 4 + ((x & 15) >> 2);
    }

    @Override
    public Biome getBiome(int x, int z) {
        return getBiome(x, 0, z);
    }

    @Override
    public Biome getBiome(int x, int y, int z) {
        int[] b = biomes();
        int i = index(b, minY, x, y, z);
        Biome biome = i < b.length ? ids.biome(b[i]) : null;
        if (biome == null) {
            throw new IllegalStateException("Biome at " + x + " " + y + " " + z + " is unknown");
        }
        return biome;
    }

    @Override
    public void setBiome(int x, int z, Biome bio) {
        for (int y = minY; y < maxY; y += 4) {
            setBiome(x, y, z, bio);
        }
    }

    @Override
    public void setBiome(int x, int y, int z, Biome bio) {
        int id = ids.id(bio);
        if (id < 0) {
            throw new IllegalArgumentException("Cannot set the biome to " + bio);
        }
        int[] b = biomes();
        int i = index(b, minY, x, y, z);
        if (i < b.length && b[i] != id) {
            b[i] = id;
            changed = true;
        }
    }
}
