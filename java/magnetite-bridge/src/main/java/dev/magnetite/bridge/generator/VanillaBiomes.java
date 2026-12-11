package dev.magnetite.bridge.generator;

import java.util.ArrayList;
import java.util.List;
import org.bukkit.block.Biome;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.WorldInfo;

/** The vanilla biomes of a world, what WorldInfo.vanillaBiomeProvider gives. */
public final class VanillaBiomes extends BiomeProvider {

    private final int world;

    /** Creates the provider. */
    public VanillaBiomes(int world) {
        this.world = world;
    }

    @Override
    public Biome getBiome(WorldInfo worldInfo, int x, int y, int z) {
        int id = GeneratorHost.vanillaBiome(world, x >> 2, y >> 2, z >> 2);
        Biome biome = id < 0 ? null : BiomeMapper.GAME.biome(id);
        if (biome == null) {
            throw new UnsupportedOperationException(
                    "Vanilla biomes are only known for worlds with a plugin generator or biome provider");
        }
        return biome;
    }

    @Override
    public List<Biome> getBiomes(WorldInfo worldInfo) {
        List<Biome> out = new ArrayList<>();
        for (int id = 0; id < BiomeMapper.GAME.count(); id++) {
            Biome b = BiomeMapper.GAME.biome(id);
            if (b != null) {
                out.add(b);
            }
        }
        return out;
    }
}
