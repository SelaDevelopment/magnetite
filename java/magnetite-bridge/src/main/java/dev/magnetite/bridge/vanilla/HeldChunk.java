package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.world.LevelAccess;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** The sections of a chunk plugins may replace and the way of new ones to Rust. */
final class HeldChunk {

    private static final VarHandle PLACE = MethodHandles.arrayElementVarHandle(LevelChunkSection[].class);
    private static final int CELLS = LiveContainer.SIDE * LiveContainer.SIDE * LiveContainer.SIDE;
    // A whole section came from the plugin.
    private static final int FLAGS = Block.UPDATE_CLIENTS | Block.UPDATE_KNOWN_SHAPE | Block.UPDATE_SKIP_ON_PLACE;

    /** The array plugins see. */
    final LevelChunkSection[] sections;

    private final WorldLevel level;
    private final int x;
    private final int z;
    private final List<LiveContainer<BlockState>> blocks = new ArrayList<>();
    private final List<LiveContainer<Holder<Biome>>> biomes = new ArrayList<>();
    private volatile WeakReference<LiveChunk> chunk = new WeakReference<>(null);

    HeldChunk(WorldLevel level, int x, int z) {
        this.level = level;
        this.x = x;
        this.z = z;
        this.sections = new LevelChunkSection[level.getSectionsCount()];
        for (int i = 0; i < sections.length; i++) {
            blocks.add(blocks(i));
            biomes.add(LiveContainer.of(new SectionCells.Biomes(level, corner(i))));
            sections[i] = LiveSection.of(blocks.get(i), biomes.get(i));
        }
    }

    private BlockPos corner(int index) {
        return new BlockPos(x << 4, level.getMinY() + index * LiveContainer.SIDE, z << 4);
    }

    private LiveContainer<BlockState> blocks(int index) {
        return LiveContainer.of(new SectionCells.States(level, corner(index), this::readAll));
    }

    /** The blocks of the whole chunk and the containers that show them. */
    private record Read(long tick, int[] states, List<LiveContainer<BlockState>> into) {
    }

    // One answer of the Server thread serves every section.
    private void readAll() {
        Read read = ServerThread.ask(() -> new Read(LiveTick.now(),
                LevelAccess.states(level.getWorld(), SectionCells.positions(corner(0), sections.length)),
                List.copyOf(blocks)));
        for (int i = 0; i < sections.length; i++) {
            PalettedContainer<BlockState> made = level.palettedContainerFactory().createForBlockStates();
            for (int cell = 0; cell < CELLS; cell++) {
                int state = read.states[i * CELLS + cell];
                // New containers hold air.
                if (state != 0) {
                    made.set(cell & 15, cell >> 8, cell >> 4 & 15, Block.stateById(state));
                }
            }
            read.into.get(i).show(read.tick, made);
        }
    }

    /** Returns the chunk plugins hold or null once none does. */
    @Nullable LiveChunk chunk() {
        return chunk.get();
    }

    void setChunk(LiveChunk made) {
        chunk = new WeakReference<>(made);
    }

    /** Writes the sections plugins replaced. Server thread only. */
    void settle() {
        for (int i = 0; i < sections.length; i++) {
            LevelChunkSection now = (LevelChunkSection) PLACE.getAcquire(sections, i);
            if (now == null) {
                PLACE.compareAndSet(sections, i, null, LiveSection.of(blocks.get(i), biomes.get(i)));
                continue;
            }
            if (LiveSection.states(now) != blocks.get(i)) {
                takeBlocks(i, now);
            }
            if (LiveSection.biomes(now) != biomes.get(i)) {
                takeBiomes(i, now);
            }
        }
    }

    // Only what differs from the blocks the plugin saw is an edit.
    private void takeBlocks(int index, LevelChunkSection now) {
        PalettedContainer<BlockState> made = LiveSection.states(now).copy();
        BlockPos corner = corner(index);
        int[] records = SectionEdits.list(made, blocks.get(index).seen(), corner, Block::getId);
        LiveContainer<BlockState> live = blocks(index);
        live.show(made);
        blocks.set(index, live);
        LiveSection.setStates(now, live);
        if (records.length > 0) {
            load();
            level.releaseTiles(x, z, corner.getY());
            LevelAccess.setAll(level.getWorld(), records, FLAGS);
        }
    }

    private void takeBiomes(int index, LevelChunkSection now) {
        PalettedContainer<Holder<Biome>> made = LiveSection.biomes(now).copy();
        BlockPos corner = corner(index);
        List<NamespacedKey> keys = new ArrayList<>();
        Map<Holder<Biome>, Integer> places = new HashMap<>();
        int[] records = SectionEdits.list(made, biomes.get(index).seen(), corner,
                biome -> places.computeIfAbsent(biome, b -> {
                    keys.add(SectionCells.key(b));
                    return keys.size() - 1;
                }));
        LiveContainer<Holder<Biome>> live = LiveContainer.of(new SectionCells.Biomes(level, corner));
        live.show(made);
        biomes.set(index, live);
        LiveSection.setBiomes(now, live);
        if (records.length > 0) {
            load();
            LevelAccess.setBiomes(level.getWorld(), records, keys);
        }
    }

    private void load() {
        if (!ServerThread.isCurrent()) {
            throw new IllegalStateException("Sections are written on the Server thread");
        }
        if (!level.getWorld().isChunkLoaded(x, z)) {
            level.getWorld().loadChunk(x, z);
        }
    }
}
