package dev.magnetite.bridge.vanilla;

import java.util.function.Predicate;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerRO;
import net.minecraft.world.level.material.FluidState;

/** A chunk section whose blocks live in Rust. */
final class LiveSection extends LevelChunkSection {

    private PalettedContainer<BlockState> blocks;
    private PalettedContainer<Holder<Biome>> biomes;

    // Never runs.
    private LiveSection(PalettedContainer<BlockState> blocks, PalettedContainerRO<Holder<Biome>> biomes) {
        super(blocks, biomes);
        throw new IllegalStateException();
    }

    static LiveSection of(WorldLevel level, BlockPos corner) {
        LiveSection made = Players.allocate(LiveSection.class);
        made.blocks = LiveContainer.of(new SectionCells.States(level, corner));
        made.biomes = LiveContainer.of(new SectionCells.Biomes(level, corner));
        return made;
    }

    @Override
    public BlockState getBlockState(int x, int y, int z) {
        return blocks.get(x, y, z);
    }

    @Override
    public FluidState getFluidState(int x, int y, int z) {
        return getBlockState(x, y, z).getFluidState();
    }

    @Override
    public void acquire() {
        // Rust guards the data.
    }

    @Override
    public void release() {
        // Rust guards the data.
    }

    @Override
    public BlockState setBlockState(int x, int y, int z, BlockState state) {
        return blocks.getAndSet(x, y, z, state);
    }

    @Override
    public BlockState setBlockState(int x, int y, int z, BlockState state, boolean checked) {
        return blocks.getAndSet(x, y, z, state);
    }

    @Override
    public boolean hasOnlyAir() {
        return !maybeHas(state -> !state.isAir());
    }

    @Override
    public boolean hasFluid() {
        return maybeHas(state -> !state.getFluidState().isEmpty());
    }

    @Override
    public boolean isRandomlyTicking() {
        return isRandomlyTickingBlocks() || isRandomlyTickingFluids();
    }

    @Override
    public boolean isRandomlyTickingBlocks() {
        return maybeHas(BlockState::isRandomlyTicking);
    }

    @Override
    public boolean isRandomlyTickingFluids() {
        return maybeHas(state -> state.getFluidState().isRandomlyTicking());
    }

    @Override
    public void recalcBlockCounts() {
        // The counts come from the blocks each time.
    }

    @Override
    public PalettedContainer<BlockState> getStates() {
        return blocks;
    }

    @Override
    public PalettedContainerRO<Holder<Biome>> getBiomes() {
        return biomes;
    }

    @Override
    public boolean maybeHas(Predicate<BlockState> test) {
        return blocks.maybeHas(test);
    }

    @Override
    public Holder<Biome> getBiome(int x, int y, int z) {
        return biomes.get(x, y, z);
    }

    @Override
    public LevelChunkSection copy() {
        return new LevelChunkSection(blocks.copy(), biomes.copy());
    }
}
