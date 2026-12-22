package dev.magnetite.bridge.vanilla;

import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.AtomicReferenceArray;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.server.level.ChunkResult;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.LightChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.RandomState;
import org.jspecify.annotations.Nullable;

/** The chunks of a world as Minecraft hands them out. */
final class LiveChunks extends ServerChunkCache {

    private static final int KEPT = 1024;

    private WorldLevel world;
    private AtomicReferenceArray<@Nullable LiveChunk> known;
    private ThreadedLevelLightEngine light;
    private @Nullable Generation generation;

    // Never runs.
    private LiveChunks() {
        super(null, null, null, null, null, null, 0, 0, false, null);
        throw new IllegalStateException();
    }

    static LiveChunks of(WorldLevel level) {
        LiveChunks made = Players.allocate(LiveChunks.class);
        made.world = level;
        made.known = new AtomicReferenceArray<>(KEPT);
        made.light = Players.allocate(Light.class);
        WorldLevel.set(ServerChunkCache.class, "level", made, level);
        WorldLevel.set(ServerChunkCache.class, "chunkMap", made, Players.allocate(Sent.class));
        return made;
    }

    /** Rust lights the blocks. */
    private static final class Light extends ThreadedLevelLightEngine {

        // Never runs.
        private Light() {
            super(null, null, false, null, null);
            throw new IllegalStateException();
        }

        @Override
        public void checkBlock(BlockPos pos) {
            // Rust lights every block that changes.
        }

        @Override
        public void updateSectionStatus(SectionPos pos, boolean empty) {
            // Rust lights every block that changes.
        }

        @Override
        public void tryScheduleUpdate() {
            // Rust lights every block that changes.
        }

        @Override
        public boolean hasLightWork() {
            return false;
        }
    }

    /** Rust sends the chunks. */
    private static final class Sent extends ChunkMap {

        // Never runs.
        private Sent() {
            super(null, null, null, null, null, null, null, null, null, null, 0, false);
            throw new IllegalStateException();
        }

        @Override
        public void resendBiomesForChunks(List<ChunkAccess> chunks) {
            // Rust sends every biome that changes.
        }
    }

    LiveChunk chunk(int x, int z) {
        int slot = (x & 31) << 5 | z & 31;
        LiveChunk found = known.get(slot);
        if (found == null || found.getPos().x() != x || found.getPos().z() != z) {
            found = LiveChunk.of(world, x, z);
            known.set(slot, found);
        }
        return found;
    }

    @Override
    public @Nullable ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
        return load || hasChunk(x, z) ? chunk(x, z) : null;
    }

    @Override
    public @Nullable LevelChunk getChunkNow(int x, int z) {
        return hasChunk(x, z) ? chunk(x, z) : null;
    }

    @Override
    public CompletableFuture<ChunkResult<ChunkAccess>> getChunkFuture(int x, int z, ChunkStatus status, boolean load) {
        ChunkAccess found = getChunk(x, z, status, load);
        return CompletableFuture.completedFuture(
                found == null ? ChunkResult.error("The chunk is not loaded") : ChunkResult.of(found));
    }

    @Override
    public @Nullable LightChunk getChunkForLighting(int x, int z) {
        return getChunkNow(x, z);
    }

    @Override
    public boolean hasChunk(int x, int z) {
        return world.getWorld().isChunkLoaded(x, z);
    }

    @Override
    public ThreadedLevelLightEngine getLightEngine() {
        return light;
    }

    private synchronized Generation generation() {
        Generation made = generation;
        if (made == null) {
            made = Generation.of(world);
            generation = made;
        }
        return made;
    }

    @Override
    public ChunkGenerator getGenerator() {
        return generation().generator();
    }

    @Override
    public RandomState randomState() {
        return generation().random();
    }

    @Override
    public void blockChanged(BlockPos pos) {
        // Rust sends every block that changes.
    }

    @Override
    public void onLightUpdate(LightLayer layer, SectionPos pos) {
        // Rust sends the light.
    }

    @Override
    public boolean isPositionTicking(long key) {
        return hasChunk(ChunkPos.getX(key), ChunkPos.getZ(key));
    }

    @Override
    public int getLoadedChunksCount() {
        return world.getWorld().getChunkCount();
    }

    @Override
    public String gatherStats() {
        return "Chunks " + getLoadedChunksCount();
    }

    @Override
    public void close() {
        // The world stays open.
    }
}
