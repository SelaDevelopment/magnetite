package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertSame;

import dev.magnetite.bridge.ServerThread;
import java.util.Arrays;
import java.util.Collection;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import java.util.function.IntConsumer;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerChunkCache;
import net.minecraft.server.level.ThreadedLevelLightEngine;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.PalettedContainerRO;
import net.minecraft.world.level.chunk.Strategy;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Tests sections that plugins read and replace from other threads. */
@Tag("vanilla")
class SectionEditsVanillaTest {

    private static final int CELLS = 4096;

    /** The blocks of a pretend world. */
    private static final class World implements LiveContainer.Cells<BlockState> {

        private final BlockState[] blocks = new BlockState[CELLS];
        private final AtomicInteger reads = new AtomicInteger();

        World(BlockState all) {
            Arrays.fill(blocks, all);
        }

        @Override
        public BlockState get(int x, int y, int z) {
            return blocks[y << 8 | z << 4 | x];
        }

        @Override
        public void set(int x, int y, int z, BlockState value) {
            blocks[y << 8 | z << 4 | x] = value;
        }

        @Override
        public List<BlockState> all() {
            reads.incrementAndGet();
            return List.of(blocks);
        }

        @Override
        public PalettedContainer<BlockState> make() {
            return PalettedContainerFactory.create(VanillaRuntime.registries()).createForBlockStates();
        }

        @Override
        public int age() {
            return 0;
        }
    }

    // Answers questions like the Server thread while a plugin works.
    private static <T> T served(Supplier<T> plugin) {
        CompletableFuture<T> work = CompletableFuture.supplyAsync(plugin);
        while (!work.isDone()) {
            ServerThread.runQueued();
            Thread.onSpinWait();
        }
        return work.join();
    }

    @Test
    void onlyCellsAPluginChangedAreEdits() {
        BlockState stone = Blocks.STONE.defaultBlockState();
        BlockState dirt = Blocks.DIRT.defaultBlockState();
        World world = new World(stone);
        LiveContainer<BlockState> live = LiveContainer.of(world);
        PalettedContainer<BlockState> made = served(() -> {
            live.refresh();
            return live.copy();
        });
        made.set(1, 2, 3, dirt);
        // The server changes another block before the section comes back.
        world.set(5, 5, 5, Blocks.GOLD_BLOCK.defaultBlockState());
        assertArrayEquals(new int[] {17, 66, 35, Block.getId(dirt)},
                SectionEdits.list(made, live.seen(), new BlockPos(16, 64, 32), Block::getId));
    }

    @Test
    void aSectionReadTwiceInATickAsksTheWorldOnce() {
        World world = new World(Blocks.STONE.defaultBlockState());
        LiveContainer<BlockState> live = LiveContainer.of(world);
        BlockState last = served(() -> {
            BlockState found = null;
            for (int i = 0; i < CELLS; i++) {
                found = live.get(i & 15, i >> 8, i >> 4 & 15);
            }
            return found;
        });
        assertSame(Blocks.STONE.defaultBlockState(), last);
        assertEquals(1, world.reads.get());
    }

    @Test
    void aWriteReachesTheWorldAndIsNoEditLater() {
        BlockState dirt = Blocks.DIRT.defaultBlockState();
        World world = new World(Blocks.STONE.defaultBlockState());
        LiveContainer<BlockState> live = LiveContainer.of(world);
        PalettedContainer<BlockState> made = served(() -> {
            live.refresh();
            live.set(4, 4, 4, dirt);
            return live.copy();
        });
        assertSame(dirt, world.get(4, 4, 4));
        assertSame(dirt, made.get(4, 4, 4));
        assertEquals(0, SectionEdits.list(made, live.seen(), BlockPos.ZERO, Block::getId).length);
    }

    @Test
    void aSectionOverTheWorldTellsWhatItHolds() {
        World world = new World(Blocks.AIR.defaultBlockState());
        LevelChunkSection section = LiveSection.of(LiveContainer.of(world), null);
        assertEquals(true, served(section::hasOnlyAir));
        World wet = new World(Blocks.WATER.defaultBlockState());
        LevelChunkSection sea = LiveSection.of(LiveContainer.of(wet), null);
        assertEquals(false, served(sea::hasOnlyAir));
        assertEquals(true, served(sea::hasFluid));
    }

    @Test
    void levelsAndChunksHaveTheMembersPluginsUse() throws ReflectiveOperationException {
        assertEquals(int.class, MinecraftServer.class.getField("currentTick").getType());
        assertNotNull(ChunkAccess.class.getField("locX"));
        assertNotNull(ChunkAccess.class.getField("locZ"));
        assertNotNull(LevelChunk.class.getField("mustNotSave"));
        assertEquals(LevelChunk.class, ServerChunkCache.class
                .getMethod("getChunkAtIfCachedImmediately", int.class, int.class).getReturnType());
        assertNotNull(Level.class.getMethod("moonrise$getEntityLookup"));
        assertNotNull(LevelChunkSection.class.getConstructor(PalettedContainer.class, PalettedContainer.class));
        assertNotNull(PalettedContainer.class.getMethod("unpack", Strategy.class,
                PalettedContainerRO.PackedData.class, Object.class, Object[].class));
        assertNotNull(ThreadedLevelLightEngine.class.getMethod("starlight$serverRelightChunks", Collection.class,
                Consumer.class, IntConsumer.class));
    }

    @Test
    void relightingReportsEveryChunk() {
        AtomicInteger each = new AtomicInteger();
        AtomicInteger all = new AtomicInteger();
        int count = ServerMembers.relight(List.of(new ChunkPos(0, 0), new ChunkPos(1, 0)),
                pos -> each.incrementAndGet(), all::set);
        assertEquals(2, count);
        assertEquals(2, each.get());
        assertEquals(2, all.get());
    }
}
