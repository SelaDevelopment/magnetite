package dev.magnetite.extractor;

import java.util.Collection;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.particles.ExplosionParticleInfo;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.Registries;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.Difficulty;
import net.minecraft.world.TickRateManager;
import net.minecraft.world.attribute.EnvironmentAttributeSystem;
import net.minecraft.world.clock.ClockManager;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.boss.enderdragon.EnderDragonPart;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.crafting.RecipeAccess;
import net.minecraft.world.level.ExplosionDamageCalculator;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.ChunkSource;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.saveddata.maps.MapId;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.scores.Scoreboard;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.world.ticks.LevelTickAccess;

/** An empty level that only exists so that entities can be made. */
public class FactLevel extends Level {

    /** A sound and how loud it is. */
    record Played(SoundEvent sound, float volume) {
    }

    private Played last;
    private final TickRateManager ticks = new TickRateManager();
    private final Scoreboard scoreboard = new Scoreboard();
    private final WorldBorder border = new WorldBorder();
    private final EnvironmentAttributeSystem attributes = EnvironmentAttributeSystem.builder().build();

    /** Makes a level with the given registries. */
    public FactLevel(RegistryAccess registries) {
        super(null, Level.OVERWORLD, registries,
                registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD),
                false, 0);
    }

    @Override
    public void sendBlockUpdated(BlockPos pos, BlockState old, BlockState current, int flags) {
    }

    /** Returns the last sound that was played and forgets it. */
    Played lastSound() {
        Played played = last;
        last = null;
        return played;
    }

    @Override
    public void playSeededSound(Entity except, double x, double y, double z, Holder<SoundEvent> sound,
            SoundSource source, float volume, float pitch, long seed) {
        last = new Played(sound.value(), volume);
    }

    @Override
    public void playSeededSound(Entity except, Entity from, Holder<SoundEvent> sound, SoundSource source,
            float volume, float pitch, long seed) {
    }

    @Override
    public void explode(Entity source, DamageSource damage, ExplosionDamageCalculator calculator, double x, double y,
            double z, float radius, boolean fire, ExplosionInteraction interaction, ParticleOptions small,
            ParticleOptions large, WeightedList<ExplosionParticleInfo> blocks, Holder<SoundEvent> sound) {
    }

    @Override
    public void setRespawnData(LevelData.RespawnData data) {
    }

    @Override
    public LevelData.RespawnData getRespawnData() {
        return LevelData.RespawnData.DEFAULT;
    }

    @Override
    public Entity getEntity(int id) {
        return null;
    }

    @Override
    public Collection<EnderDragonPart> dragonParts() {
        return List.of();
    }

    @Override
    public TickRateManager tickRateManager() {
        return ticks;
    }

    @Override
    public MapItemSavedData getMapData(MapId id) {
        return null;
    }

    @Override
    public void destroyBlockProgress(int id, BlockPos pos, int progress) {
    }

    @Override
    public Scoreboard getScoreboard() {
        return scoreboard;
    }

    @Override
    public RecipeAccess recipeAccess() {
        throw new UnsupportedOperationException();
    }

    @Override
    protected LevelEntityGetter<Entity> getEntities() {
        throw new UnsupportedOperationException();
    }

    @Override
    public ClockManager clockManager() {
        throw new UnsupportedOperationException();
    }

    @Override
    public EnvironmentAttributeSystem environmentAttributes() {
        return attributes;
    }

    @Override
    public ChunkSource getChunkSource() {
        throw new UnsupportedOperationException();
    }

    @Override
    public void levelEvent(Entity source, int type, BlockPos pos, int data) {
    }

    @Override
    public void gameEvent(Holder<GameEvent> event, Vec3 position, GameEvent.Context context) {
    }

    @Override
    public List<? extends Player> players() {
        return List.of();
    }

    @Override
    public Holder<Biome> getUncachedBiome(int x, int y, int z) {
        throw new UnsupportedOperationException();
    }

    @Override
    public Difficulty getDifficulty() {
        return Difficulty.NORMAL;
    }

    @Override
    public long getGameTime() {
        return 0;
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        return Blocks.AIR.defaultBlockState();
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return Fluids.EMPTY.defaultFluidState();
    }

    @Override
    public int getSeaLevel() {
        return 63;
    }

    @Override
    public FeatureFlagSet enabledFeatures() {
        return FeatureFlags.REGISTRY.allFlags();
    }

    @Override
    public WorldBorder getWorldBorder() {
        return border;
    }

    @Override
    public LevelTickAccess<Block> getBlockTicks() {
        return BlackholeTickAccess.emptyLevelList();
    }

    @Override
    public LevelTickAccess<Fluid> getFluidTicks() {
        return BlackholeTickAccess.emptyLevelList();
    }
}
