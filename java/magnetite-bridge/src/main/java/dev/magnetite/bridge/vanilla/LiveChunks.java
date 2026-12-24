package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.world.LevelAccess;
import java.lang.reflect.Constructor;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReferenceArray;
import java.util.function.Predicate;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.core.BlockPos;
import net.minecraft.core.SectionPos;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.server.level.ChunkHolder;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.server.level.ChunkResult;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.server.level.TicketType;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.DataLayer;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.LightChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.lighting.LayerLightEventListener;
import net.minecraft.world.level.storage.SavedDataStorage;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** The chunks of a world as Minecraft hands them out. */
final class LiveChunks extends ServerChunkCache {

    private static final int KEPT = 1024;
    // Sections one call to Rust carries.
    private static final int TOGETHER = 256;
    private static final long LONGEST = TimeUnit.MILLISECONDS.toNanos(10);

    private WorldLevel world;
    private AtomicReferenceArray<@Nullable LiveChunk> known;
    private ThreadedLevelLightEngine light;
    private Map<Long, HeldChunk> held;
    private @Nullable Generation generation;
    private @Nullable SavedDataStorage storage;

    // Never runs.
    private LiveChunks() {
        super(null, null, null, null, null, null, 0, 0, false, null);
        throw new IllegalStateException();
    }

    static LiveChunks of(WorldLevel level) {
        LiveChunks made = Players.allocate(LiveChunks.class);
        made.world = level;
        made.known = new AtomicReferenceArray<>(KEPT);
        made.held = new ConcurrentHashMap<>();
        Light light = Players.allocate(Light.class);
        light.world = level;
        made.light = light;
        WorldLevel.set(ServerChunkCache.class, "level", made, level);
        WorldLevel.set(ServerChunkCache.class, "chunkMap", made, Players.allocate(Sent.class));
        WorldLevel.set(ServerChunkCache.class, "lightEngine", made, light);
        WorldLevel.set(ServerChunkCache.class, "mainThread", made, ServerThread.get());
        WorldLevel.set(ServerChunkCache.class, "mainThreadProcessor", made, queue(made, level));
        LiveTick.watch(made);
        return made;
    }

    // The queue of tasks that plugins hand to the chunk source.
    static Object queue(LiveChunks chunks, WorldLevel level) {
        try {
            Constructor<?> made = Class.forName(ServerChunkCache.class.getName() + "$MainThreadExecutor")
                    .getDeclaredConstructors()[0];
            made.setAccessible(true);
            return made.newInstance(chunks, level);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make the task queue of a chunk source", e);
        }
    }

    /** Rust lights the blocks. */
    static final class Light extends ThreadedLevelLightEngine {

        private WorldLevel world;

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

        @Override
        public LayerLightEventListener getLayerListener(LightLayer layer) {
            return new LiveLight(world, layer);
        }

        @Override
        public void queueSectionData(LightLayer layer, SectionPos pos, @Nullable DataLayer data) {
            // Rust computes the light.
        }

        @Override
        public int getRawBrightness(BlockPos pos, int darkening) {
            return world.getRawBrightness(pos, darkening);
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
        protected @Nullable ChunkHolder getVisibleChunkIfPresent(long key) {
            return null;
        }

        @Override
        public List<ServerPlayer> getPlayers(ChunkPos pos, boolean edge) {
            return List.of();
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
            found = held(x, z);
            known.set(slot, found);
        }
        LiveTick.watch(this);
        return found;
    }

    // One chunk object per place as long as a plugin holds it.
    private LiveChunk held(int x, int z) {
        LiveChunk[] out = new LiveChunk[1];
        held.compute(ChunkPos.pack(x, z), (key, before) -> {
            HeldChunk now = before == null ? new HeldChunk(world, x, z) : before;
            LiveChunk chunk = now.chunk();
            if (chunk == null) {
                chunk = LiveChunk.of(world, x, z, now);
                now.setChunk(chunk);
            }
            out[0] = chunk;
            return now;
        });
        return out[0];
    }

    /** Tells whether the server still has the world. */
    boolean open() {
        return ((MagnetiteServer) Bukkit.getServer()).isOpen(world.getWorld());
    }

    /** Writes the sections plugins replaced and forgets chunks no plugin holds. */
    void settle() {
        settle(false);
    }

    /** Writes every section plugins replaced at once. */
    void settleAll() {
        settle(true);
    }

    private void settle(boolean all) {
        long start = System.nanoTime();
        long tick = LiveTick.now();
        while (pollTask() && System.nanoTime() - start < LONGEST) {
            // Tasks of plugins run one by one.
        }
        LevelAccess.SectionWrites out = new LevelAccess.SectionWrites();
        for (Map.Entry<Long, HeldChunk> entry : held.entrySet()) {
            HeldChunk chunk = entry.getValue();
            if (!all && !chunk.due(tick)) {
                continue;
            }
            // The rest of a large edit lands in the next ticks.
            if (!all && System.nanoTime() - start > LONGEST) {
                break;
            }
            boolean free = chunk.chunk() == null;
            settle(() -> chunk.settle(out));
            if (out.count() >= TOGETHER) {
                settle(() -> LevelAccess.setSections(world.getWorld(), out));
            }
            if (free) {
                held.computeIfPresent(entry.getKey(), (key, now) -> now.chunk() == null ? null : now);
            }
        }
        settle(() -> LevelAccess.setSections(world.getWorld(), out));
    }

    // One broken section stops no other.
    private static void settle(Runnable work) {
        try {
            work.run();
        } catch (RuntimeException e) {
            Logger.getLogger("Magnetite").log(Level.SEVERE, "Could not write the sections of a plugin", e);
        }
    }

    /** Writes the sections plugins replaced in the chunk of a block. */
    void settle(BlockPos pos) {
        if (ServerThread.isCurrent() && !held.isEmpty()) {
            HeldChunk found = held.get(ChunkPos.pack(pos.getX() >> 4, pos.getZ() >> 4));
            if (found != null) {
                found.settle();
            }
        }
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
    public void sendToTrackingPlayers(Entity entity, Packet<? super ClientGamePacketListener> packet) {
        sendToTrackingPlayersFiltered(entity, packet, player -> true);
    }

    @Override
    public void sendToTrackingPlayersAndSelf(Entity entity, Packet<? super ClientGamePacketListener> packet) {
        sendToTrackingPlayers(entity, packet);
        if (entity instanceof ServerPlayer self) {
            self.connection.send(packet);
        }
    }

    @Override
    public void sendToTrackingPlayersFiltered(Entity entity, Packet<? super ClientGamePacketListener> packet,
            Predicate<ServerPlayer> to) {
        CraftEntity known = entity instanceof ServerPlayer player ? player.getBukkitEntity()
                : BukkitMembers.linked(entity);
        if (known == null) {
            return;
        }
        for (Player player : known.getTrackedBy()) {
            ServerPlayer viewer = ((CraftPlayer) player).getHandle();
            if (to.test(viewer)) {
                viewer.connection.send(packet);
            }
        }
    }

    @Override
    public void addTicketWithRadius(TicketType type, ChunkPos pos, int radius) {
        LevelAccess.keep(world.getWorld(), pos.x(), pos.z());
    }

    @Override
    public void removeTicketWithRadius(TicketType type, ChunkPos pos, int radius) {
        // No ticket was kept.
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

    /** Keeps the storage a plugin made for this level. */
    void keep(SavedDataStorage made) {
        storage = made;
    }

    @Override
    public SavedDataStorage getDataStorage() {
        return storage;
    }

    /** Removes the world when a plugin made it for a short time. */
    @Override
    public void close() {
        if (storage != null) {
            TemporaryLevels.close(world.getWorld());
        }
    }
}
