package dev.magnetite.bridge.generator;

import org.bukkit.block.Biome;
import org.bukkit.generator.ChunkGenerator;
import org.jspecify.annotations.Nullable;

/** The biomes of a chunk for the old whole chunk generator call, one biome per block like Paper. */
@SuppressWarnings({"deprecation", "removal"})
final class LegacyBiomeGrid implements ChunkGenerator.BiomeGrid {

    private @Nullable BiomeColumn biomes;
    private final int minY;
    private final int maxY;
    private final BiomeMapper ids;

    LegacyBiomeGrid(BiomeColumn biomes, int minY, int maxY, BiomeMapper ids) {
        this.biomes = biomes;
        this.minY = minY;
        this.maxY = maxY;
        this.ids = ids;
    }

    /** Ends access, the call returned. */
    void breakLink() {
        biomes = null;
    }

    private BiomeColumn biomes() {
        BiomeColumn b = biomes;
        if (b == null) {
            throw new IllegalStateException("Biome grid is no longer valid");
        }
        return b;
    }

    @Override
    public Biome getBiome(int x, int z) {
        return getBiome(x, 0, z);
    }

    @Override
    public Biome getBiome(int x, int y, int z) {
        Biome biome = ids.biome(biomes().get(x, y, z));
        if (biome == null) {
            throw new IllegalStateException("Biome at " + x + " " + y + " " + z + " is unknown");
        }
        return biome;
    }

    @Override
    public void setBiome(int x, int z, Biome bio) {
        for (int y = minY; y < maxY; y++) {
            setBiome(x, y, z, bio);
        }
    }

    @Override
    public void setBiome(int x, int y, int z, Biome bio) {
        int id = ids.id(bio);
        if (id < 0) {
            throw new IllegalArgumentException("Cannot set the biome to " + bio);
        }
        biomes().set(x, y, z, id);
    }
}
