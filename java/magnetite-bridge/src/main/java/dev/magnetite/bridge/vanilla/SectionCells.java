package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.world.LevelAccess;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainer;

/** The values of one chunk section. */
final class SectionCells {

    private static final int COUNT = LiveContainer.SIDE * LiveContainer.SIDE * LiveContainer.SIDE;

    private SectionCells() {
    }

    /** The block states from a corner on. */
    record States(WorldLevel level, BlockPos corner) implements LiveContainer.Cells<BlockState> {

        @Override
        public BlockState get(int x, int y, int z) {
            return level.getBlockState(corner.offset(x, y, z));
        }

        @Override
        public void set(int x, int y, int z, BlockState state) {
            level.setAlone(corner.offset(x, y, z), state);
        }

        @Override
        public List<BlockState> all() {
            int[] at = new int[COUNT * 3];
            for (int i = 0; i < COUNT; i++) {
                at[i * 3] = corner.getX() + (i & 15);
                at[i * 3 + 1] = corner.getY() + (i >> 8);
                at[i * 3 + 2] = corner.getZ() + (i >> 4 & 15);
            }
            List<BlockState> out = new ArrayList<>(COUNT);
            for (int state : LevelAccess.states(level.getWorld(), at)) {
                out.add(Block.stateById(state));
            }
            return out;
        }

        @Override
        public PalettedContainer<BlockState> make() {
            return level.palettedContainerFactory().createForBlockStates();
        }
    }

    /** The biomes from a corner on. */
    record Biomes(WorldLevel level, BlockPos corner) implements LiveContainer.Cells<Holder<Biome>> {

        @Override
        public Holder<Biome> get(int x, int y, int z) {
            return level.getBiome(corner.offset(x, y, z));
        }

        @Override
        public void set(int x, int y, int z, Holder<Biome> biome) {
            level.setBiome(corner.offset(x, y, z), biome);
        }

        @Override
        public List<Holder<Biome>> all() {
            List<Holder<Biome>> out = new ArrayList<>(COUNT);
            for (int i = 0; i < COUNT; i++) {
                out.add(get(i & 15, i >> 8, i >> 4 & 15));
            }
            return out;
        }

        @Override
        public PalettedContainer<Holder<Biome>> make() {
            return level.palettedContainerFactory().createForBiomes();
        }
    }
}
