// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import dev.magnetite.bridge.vanilla.Captures;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.attribute.EnvironmentAttributeReader;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkSource;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.ticks.LevelTickAccess;
import org.bukkit.craftbukkit.block.CraftBlockState;
import org.jspecify.annotations.Nullable;

/** A level that keeps the blocks it gets instead of placing them. */
public class BlockStateListPopulator implements WorldGenLevel {

    private final LevelAccessor level;
    private final Map<BlockPos, CraftBlockState> kept = new LinkedHashMap<>();
    private final Map<BlockPos, BlockEntity> entities = new LinkedHashMap<>();

    /** Shows this level under the blocks. */
    public BlockStateListPopulator(LevelAccessor level) {
        this.level = level;
    }

    /** Returns the kept blocks. */
    public List<CraftBlockState> getSnapshotBlocks() {
        return List.copyOf(kept.values());
    }

    /** Places the kept blocks. */
    public void placeBlocks() {
        kept.values().forEach(block -> level.setBlock(block.getPosition(), block.getHandle(), block.getFlags()));
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        CraftBlockState found = kept.get(pos);
        return found == null ? level.getBlockState(pos) : found.getHandle();
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return getBlockState(pos).getFluidState();
    }

    @Override
    public @Nullable BlockEntity getBlockEntity(BlockPos pos) {
        return kept.containsKey(pos) ? entities.get(pos) : level.getBlockEntity(pos);
    }

    @Override
    public boolean setBlock(BlockPos pos, BlockState state, int flags, int limit) {
        BlockPos at = pos.immutable();
        kept.put(at, Captures.snapshot(getMinecraftWorld(), at, state, flags));
        BlockEntity made = Captures.entity(getMinecraftWorld(), at, state);
        if (made == null) {
            entities.remove(at);
        } else {
            entities.put(at, made);
        }
        return true;
    }

    @Override
    public boolean removeBlock(BlockPos pos, boolean moved) {
        return setBlock(pos, getFluidState(pos).createLegacyBlock(), Block.UPDATE_ALL);
    }

    @Override
    public boolean destroyBlock(BlockPos pos, boolean drop, @Nullable Entity by, int limit) {
        return !getBlockState(pos).isAir() && removeBlock(pos, false);
    }

    /** Returns the level of the server. */
    public ServerLevel getMinecraftWorld() {
        return getLevel();
    }

    @Override
    public ServerLevel getLevel() {
        return level instanceof WorldGenLevel shown ? shown.getLevel() : (ServerLevel) level;
    }

    @Override
    public long getSeed() {
        return getLevel().getSeed();
    }

    @Override
    public boolean isStateAtPosition(BlockPos pos, Predicate<BlockState> wanted) {
        return wanted.test(getBlockState(pos));
    }

    @Override
    public boolean isFluidAtPosition(BlockPos pos, Predicate<FluidState> wanted) {
        return wanted.test(getFluidState(pos));
    }

    @Override
    public <T extends Entity> List<T> getEntities(EntityTypeTest<Entity, T> type, AABB box,
            Predicate<? super T> filter) {
        return level.getEntities(type, box, filter);
    }

    @Override
    public void addParticle(ParticleOptions particle, double x, double y, double z, double dx, double dy, double dz) {
        // Kept blocks show nothing.
    }

    @Override
    public void gameEvent(Holder<GameEvent> event, Vec3 at, GameEvent.Context context) {
        // Kept blocks tell nobody.
    }

    @Override
    public void levelEvent(@Nullable Entity but, int event, BlockPos pos, int data) {
        // Kept blocks show nothing.
    }

    @Override
    public void playSound(@Nullable Entity but, BlockPos pos, SoundEvent sound, SoundSource source, float volume,
            float pitch) {
        // Kept blocks make no sound.
    }

    @Override
    public DifficultyInstance getCurrentDifficultyAt(BlockPos pos) {
        return getLevel().getCurrentDifficultyAt(pos);
    }

    @Override
    public ChunkSource getChunkSource() {
        return level.getChunkSource();
    }

    @Override
    public DimensionType dimensionType() {
        return level.dimensionType();
    }

    @Override
    public EnvironmentAttributeReader environmentAttributes() {
        return level.environmentAttributes();
    }

    @Override
    public FeatureFlagSet enabledFeatures() {
        return level.enabledFeatures();
    }

    @Override
    public Holder<Biome> getUncachedBiome(int x, int y, int z) {
        return level.getUncachedBiome(x, y, z);
    }

    @Override
    public LevelData getLevelData() {
        return level.getLevelData();
    }

    @Override
    public LevelLightEngine getLightEngine() {
        return level.getLightEngine();
    }

    @Override
    public LevelTickAccess<Block> getBlockTicks() {
        return level.getBlockTicks();
    }

    @Override
    public LevelTickAccess<Fluid> getFluidTicks() {
        return level.getFluidTicks();
    }

    @Override
    public MinecraftServer getServer() {
        return level.getServer();
    }

    @Override
    public RandomSource getRandom() {
        return level.getRandom();
    }

    @Override
    public RegistryAccess registryAccess() {
        return level.registryAccess();
    }

    @Override
    public WorldBorder getWorldBorder() {
        return level.getWorldBorder();
    }

    @Override
    public boolean isClientSide() {
        return level.isClientSide();
    }

    @Override
    public int getHeight(Heightmap.Types type, int x, int z) {
        return level.getHeight(type, x, z);
    }

    @Override
    public int getSeaLevel() {
        return level.getSeaLevel();
    }

    @Override
    public int getSkyDarken() {
        return level.getSkyDarken();
    }

    @Override
    public long nextSubTickCount() {
        return level.nextSubTickCount();
    }

    @Override
    public List<? extends Player> players() {
        return level.players();
    }

    @Override
    public List<Entity> getEntities(@Nullable Entity but, AABB box, Predicate<? super Entity> filter) {
        return level.getEntities(but, box, filter);
    }

    @Override
    public @Nullable ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
        return level.getChunk(x, z, status, load);
    }
}
