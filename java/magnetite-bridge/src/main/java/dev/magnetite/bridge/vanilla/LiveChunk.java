package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.world.LevelAccess;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.server.level.FullChunkStatus;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.material.FluidState;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.jspecify.annotations.Nullable;

/** A chunk whose blocks live in Rust. */
final class LiveChunk extends LevelChunk {

    private WorldLevel world;
    private int sectionCount;

    // Never runs.
    private LiveChunk(Level level, ChunkPos pos) {
        super(level, pos);
        throw new IllegalStateException();
    }

    static LiveChunk of(WorldLevel level, int x, int z) {
        LiveChunk made = Players.allocate(LiveChunk.class);
        made.world = level;
        made.sectionCount = level.getSectionsCount();
        WorldLevel.set(LevelChunk.class, "level", made, level);
        WorldLevel.set(ChunkAccess.class, "chunkPos", made, new ChunkPos(x, z));
        WorldLevel.set(ChunkAccess.class, "levelHeightAccessor", made, level);
        WorldLevel.set(ChunkAccess.class, "sections", made, new LevelChunkSection[made.sectionCount]);
        WorldLevel.set(ChunkAccess.class, "heightmaps", made, new HashMap<>());
        return made;
    }

    private BlockPos inside(int x, int y, int z) {
        return new BlockPos(chunkPos.getMinBlockX() + (x & 15), y, chunkPos.getMinBlockZ() + (z & 15));
    }

    @Override
    public LevelChunkSection getSection(int index) {
        LevelChunkSection known = sections[index];
        if (known == null) {
            known = LiveSection.of(world, inside(0, world.getMinY() + index * LiveContainer.SIDE, 0));
            sections[index] = known;
        }
        return known;
    }

    @Override
    public LevelChunkSection[] getSections() {
        for (int i = 0; i < sectionCount; i++) {
            getSection(i);
        }
        return sections;
    }

    @Override
    public BlockState getBlockState(BlockPos pos) {
        return world.getBlockState(inside(pos.getX(), pos.getY(), pos.getZ()));
    }

    @Override
    public FluidState getFluidState(BlockPos pos) {
        return getBlockState(pos).getFluidState();
    }

    @Override
    public FluidState getFluidState(int x, int y, int z) {
        return getBlockState(new BlockPos(x, y, z)).getFluidState();
    }

    @Override
    public @Nullable BlockState setBlockState(BlockPos pos, BlockState state, int flags) {
        return world.setInChunk(inside(pos.getX(), pos.getY(), pos.getZ()), state, flags);
    }

    @Override
    public @Nullable BlockEntity getBlockEntity(BlockPos pos) {
        return world.getBlockEntity(inside(pos.getX(), pos.getY(), pos.getZ()));
    }

    @Override
    public @Nullable BlockEntity getBlockEntity(BlockPos pos, EntityCreationType type) {
        return getBlockEntity(pos);
    }

    @Override
    public void addAndRegisterBlockEntity(BlockEntity made) {
        world.setBlockEntity(made);
    }

    @Override
    public void setBlockEntity(BlockEntity made) {
        world.setBlockEntity(made);
    }

    @Override
    public void removeBlockEntity(BlockPos pos) {
        world.removeBlockEntity(pos);
    }

    @Override
    public @Nullable CompoundTag getBlockEntityNbtForSaving(BlockPos pos, HolderLookup.Provider registries) {
        BlockEntity found = getBlockEntity(pos);
        return found == null ? null : found.saveWithFullMetadata(registries);
    }

    @Override
    public Set<BlockPos> getBlockEntitiesPos() {
        Set<BlockPos> out = new HashSet<>();
        for (LevelAccess.Tile tile : LevelAccess.tiles(world.getWorld(), chunkPos.x(), chunkPos.z())) {
            out.add(new BlockPos(tile.x(), tile.y(), tile.z()));
        }
        return out;
    }

    @Override
    public Map<BlockPos, BlockEntity> getBlockEntities() {
        Map<BlockPos, BlockEntity> out = new HashMap<>();
        for (BlockPos pos : getBlockEntitiesPos()) {
            BlockEntity found = world.getBlockEntity(pos);
            if (found != null) {
                out.put(pos, found);
            }
        }
        return out;
    }

    @Override
    @SuppressWarnings("deprecation")
    public void addEntity(Entity entity) {
        LiveEntity.add(world, entity, SpawnReason.DEFAULT);
    }

    @Override
    public Holder<Biome> getBiome(int x, int y, int z) {
        return world.getBiome(inside(x, y, z));
    }

    @Override
    public int getHeight(Heightmap.Types type, int x, int z) {
        BlockPos at = inside(x, 0, z);
        return world.getHeight(type, at.getX(), at.getZ()) - 1;
    }

    @Override
    public boolean isEmpty() {
        return false;
    }

    @Override
    public void markUnsaved() {
        // Rust knows what to save.
    }

    @Override
    public boolean isUnsaved() {
        return false;
    }

    @Override
    public boolean isLightCorrect() {
        return true;
    }

    @Override
    public ChunkStatus getPersistedStatus() {
        return ChunkStatus.FULL;
    }

    @Override
    public FullChunkStatus getFullStatus() {
        return FullChunkStatus.ENTITY_TICKING;
    }
}
