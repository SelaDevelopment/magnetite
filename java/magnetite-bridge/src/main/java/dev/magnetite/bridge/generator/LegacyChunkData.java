package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.world.LegacyData;
import org.bukkit.HeightMap;
import org.bukkit.Material;
import org.bukkit.block.Biome;
import org.bukkit.block.data.BlockData;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.material.MaterialData;

/** Chunk data that the old whole chunk generator call fills. */
@SuppressWarnings({"deprecation", "removal"})
public final class LegacyChunkData implements ChunkGenerator.ChunkData {

    private static final int SECTION = 4096;

    private final int minY;
    private final int maxY;
    private final int[][] sections;
    private final BlockMapper blocks;

    /** Creates empty data for a world height. */
    public LegacyChunkData(int minY, int maxY) {
        this(minY, maxY, BlockMapper.GAME);
    }

    LegacyChunkData(int minY, int maxY, BlockMapper blocks) {
        this.minY = minY;
        this.maxY = maxY;
        this.sections = new int[Math.max(0, (maxY - minY) >> 4)][];
        this.blocks = blocks;
    }

    /** Copies every written section over chunk states. */
    void applyTo(int[] states, int statesMinY) {
        for (int s = 0; s < sections.length; s++) {
            int[] section = sections[s];
            if (section == null) {
                continue;
            }
            int offset = (minY + s * 16 - statesMinY) * 256;
            if (offset >= 0 && offset + SECTION <= states.length) {
                System.arraycopy(section, 0, states, offset, SECTION);
            }
        }
    }

    private boolean inside(int x, int y, int z) {
        return x == (x & 15) && z == (z & 15) && y >= minY && y < maxY;
    }

    private void set(int x, int y, int z, int state) {
        if (!inside(x, y, z)) {
            return;
        }
        int s = (y - minY) >> 4;
        int[] section = sections[s];
        if (section == null) {
            section = new int[SECTION];
            sections[s] = section;
        }
        section[(((y - minY) & 15) * 16 + z) * 16 + x] = state;
    }

    private int get(int x, int y, int z) {
        if (!inside(x, y, z)) {
            return 0;
        }
        int[] section = sections[(y - minY) >> 4];
        return section == null ? 0 : section[(((y - minY) & 15) * 16 + z) * 16 + x];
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
        throw new UnsupportedOperationException("Unsupported, in older chunk generator api");
    }

    @Override
    public void setBlock(int x, int y, int z, Material material) {
        set(x, y, z, stateOf(material));
    }

    @Override
    public void setBlock(int x, int y, int z, MaterialData material) {
        setBlock(x, y, z, LegacyData.blockData(material));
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
        setRegion(xMin, yMin, zMin, xMax, yMax, zMax, LegacyData.blockData(material));
    }

    @Override
    public void setRegion(int xMin, int yMin, int zMin, int xMax, int yMax, int zMax, BlockData blockData) {
        region(xMin, yMin, zMin, xMax, yMax, zMax, blocks.state(blockData));
    }

    private void region(int xMin, int yMin, int zMin, int xMax, int yMax, int zMax, int state) {
        if (xMin > 15 || yMin >= maxY || zMin > 15) {
            return;
        }
        for (int y = Math.max(yMin, minY); y < Math.min(yMax, maxY); y++) {
            for (int z = Math.max(zMin, 0); z < Math.min(zMax, 16); z++) {
                for (int x = Math.max(xMin, 0); x < Math.min(xMax, 16); x++) {
                    set(x, y, z, state);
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
        return LegacyData.materialData(getBlockData(x, y, z));
    }

    @Override
    public BlockData getBlockData(int x, int y, int z) {
        return blocks.data(get(x, y, z));
    }

    @Override
    public byte getData(int x, int y, int z) {
        return LegacyData.rawData(getBlockData(x, y, z));
    }

    @Override
    public int getHeight(HeightMap heightMap, int x, int z) {
        throw new UnsupportedOperationException("Unsupported, in older chunk generator api");
    }
}
