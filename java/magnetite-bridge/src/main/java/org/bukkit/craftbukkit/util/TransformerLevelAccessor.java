// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import java.util.List;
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
import org.jspecify.annotations.Nullable;

/** A level that passes every call on to another one. */
public class TransformerLevelAccessor implements WorldGenLevel {

    private WorldGenLevel delegate;

    /** Sets the level that gets the calls. */
    public void setDelegate(WorldGenLevel delegate) {
        this.delegate = delegate;
    }

    /** Returns the level that gets the calls. */
    public WorldGenLevel getDelegate() {
        return delegate;
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        return delegate.getBlockState(pos);
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return delegate.getFluidState(pos);
    }

    @Override
    public @Nullable BlockEntity getBlockEntity(BlockPos pos) {
        return delegate.getBlockEntity(pos);
    }

    @Override
    public boolean setBlock(BlockPos pos, BlockState state, int flags, int limit) {
        return delegate.setBlock(pos, state, flags, limit);
    }

    @Override
    public boolean removeBlock(BlockPos pos, boolean moved) {
        return delegate.removeBlock(pos, moved);
    }

    @Override
    public boolean destroyBlock(BlockPos pos, boolean drop, @Nullable Entity by, int limit) {
        return delegate.destroyBlock(pos, drop, by, limit);
    }

    @Override
    public ServerLevel getLevel() {
        return delegate.getLevel();
    }

    @Override
    public long getSeed() {
        return delegate.getSeed();
    }

    @Override
    public boolean isStateAtPosition(BlockPos pos, Predicate<BlockState> wanted) {
        return delegate.isStateAtPosition(pos, wanted);
    }

    @Override
    public boolean isFluidAtPosition(BlockPos pos, Predicate<FluidState> wanted) {
        return delegate.isFluidAtPosition(pos, wanted);
    }

    @Override
    public boolean addFreshEntity(Entity entity) {
        return delegate.addFreshEntity(entity);
    }

    @Override
    public void addParticle(ParticleOptions particle, double x, double y, double z, double dx, double dy, double dz) {
        delegate.addParticle(particle, x, y, z, dx, dy, dz);
    }

    @Override
    public void gameEvent(Holder<GameEvent> event, Vec3 at, GameEvent.Context context) {
        delegate.gameEvent(event, at, context);
    }

    @Override
    public void levelEvent(@Nullable Entity but, int event, BlockPos pos, int data) {
        delegate.levelEvent(but, event, pos, data);
    }

    @Override
    public void playSound(@Nullable Entity but, BlockPos pos, SoundEvent sound, SoundSource source, float volume,
            float pitch) {
        delegate.playSound(but, pos, sound, source, volume, pitch);
    }

    @Override
    public <T extends Entity> List<T> getEntities(EntityTypeTest<Entity, T> type, AABB box,
            Predicate<? super T> filter) {
        return delegate.getEntities(type, box, filter);
    }

    @Override
    public DifficultyInstance getCurrentDifficultyAt(BlockPos pos) {
        return delegate.getCurrentDifficultyAt(pos);
    }

    @Override
    public ChunkSource getChunkSource() {
        return delegate.getChunkSource();
    }

    @Override
    public DimensionType dimensionType() {
        return delegate.dimensionType();
    }

    @Override
    public EnvironmentAttributeReader environmentAttributes() {
        return delegate.environmentAttributes();
    }

    @Override
    public FeatureFlagSet enabledFeatures() {
        return delegate.enabledFeatures();
    }

    @Override
    public Holder<Biome> getUncachedBiome(int x, int y, int z) {
        return delegate.getUncachedBiome(x, y, z);
    }

    @Override
    public LevelData getLevelData() {
        return delegate.getLevelData();
    }

    @Override
    public LevelLightEngine getLightEngine() {
        return delegate.getLightEngine();
    }

    @Override
    public LevelTickAccess<Block> getBlockTicks() {
        return delegate.getBlockTicks();
    }

    @Override
    public LevelTickAccess<Fluid> getFluidTicks() {
        return delegate.getFluidTicks();
    }

    @Override
    public MinecraftServer getServer() {
        return delegate.getServer();
    }

    @Override
    public RandomSource getRandom() {
        return delegate.getRandom();
    }

    @Override
    public RegistryAccess registryAccess() {
        return delegate.registryAccess();
    }

    @Override
    public WorldBorder getWorldBorder() {
        return delegate.getWorldBorder();
    }

    @Override
    public boolean isClientSide() {
        return delegate.isClientSide();
    }

    @Override
    public int getHeight(Heightmap.Types type, int x, int z) {
        return delegate.getHeight(type, x, z);
    }

    @Override
    public int getSeaLevel() {
        return delegate.getSeaLevel();
    }

    @Override
    public int getSkyDarken() {
        return delegate.getSkyDarken();
    }

    @Override
    public long nextSubTickCount() {
        return delegate.nextSubTickCount();
    }

    @Override
    public List<? extends Player> players() {
        return delegate.players();
    }

    @Override
    public List<Entity> getEntities(@Nullable Entity but, AABB box, Predicate<? super Entity> filter) {
        return delegate.getEntities(but, box, filter);
    }

    @Override
    public @Nullable ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
        return delegate.getChunk(x, z, status, load);
    }
}
