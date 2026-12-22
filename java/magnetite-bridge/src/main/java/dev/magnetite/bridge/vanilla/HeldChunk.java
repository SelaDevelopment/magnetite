package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.world.LevelAccess;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.lang.ref.WeakReference;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.network.FriendlyByteBuf;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainer;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** The sections of a chunk plugins may replace and the way of new ones to Rust. */
final class HeldChunk {

    private static final VarHandle PLACE = MethodHandles.arrayElementVarHandle(LevelChunkSection[].class);
    private static final int PATIENCE = 60;
    // Ticks a plugin counts as working with a chunk after its last use.
    private static final int BUSY = 100;
    private static final int TURNS = 20;

    /** The array plugins see. */
    final LevelChunkSection[] sections;

    private final WorldLevel level;
    private final int x;
    private final int z;
    private final List<LiveContainer<BlockState>> blocks = new ArrayList<>();
    private final List<LiveContainer<Holder<Biome>>> biomes = new ArrayList<>();
    private volatile long used;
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
    private record Read(long tick, byte @Nullable [] sections, List<LiveContainer<BlockState>> into) {
    }

    // One answer of the Server thread serves every section.
    private void readAll() {
        use();
        Read read = ask();
        while (read.sections == null) {
            bring();
            read = ask();
        }
        FriendlyByteBuf in = new FriendlyByteBuf(Unpooled.wrappedBuffer(read.sections));
        int count = in.readIntLE();
        for (int i = 0; i < count; i++) {
            PalettedContainer<BlockState> made = level.palettedContainerFactory().createForBlockStates();
            made.read(in);
            read.into.get(i).show(read.tick, made);
        }
    }

    private Read ask() {
        return ServerThread.ask(() -> new Read(LiveTick.now(), LevelAccess.sections(level.getWorld(), x, z),
                List.copyOf(blocks)));
    }

    // Waits until the chunk is loaded.
    private void bring() {
        if (ServerThread.isCurrent()) {
            loaded(level.getWorld().loadChunk(x, z, true));
            return;
        }
        try {
            loaded(LevelAccess.load(level.getWorld(), x, z).get(PATIENCE, TimeUnit.SECONDS));
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("Interrupted while a chunk loads", e);
        } catch (ExecutionException | TimeoutException e) {
            throw new IllegalStateException("The chunk " + x + " " + z + " did not load", e);
        }
    }

    // Stops a read of a chunk that cannot load.
    private void loaded(boolean ok) {
        if (!ok) {
            throw new IllegalStateException("The chunk " + x + " " + z + " did not load");
        }
    }

    /** Notes that a plugin works with the chunk. */
    void use() {
        used = LiveTick.now();
    }

    /** Tells whether to look for new sections in a tick. Chunks no plugin used lately take turns. */
    boolean due(long tick) {
        return tick - used < BUSY || (tick + x + z) % TURNS == 0;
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
        LevelAccess.SectionWrites out = new LevelAccess.SectionWrites();
        settle(out);
        LevelAccess.setSections(level.getWorld(), out);
    }

    /** Collects the sections plugins replaced. Server thread only. */
    void settle(LevelAccess.SectionWrites out) {
        for (int i = 0; i < sections.length; i++) {
            LevelChunkSection now = (LevelChunkSection) PLACE.getAcquire(sections, i);
            if (now == null) {
                PLACE.compareAndSet(sections, i, null, LiveSection.of(blocks.get(i), biomes.get(i)));
                continue;
            }
            if (LiveSection.states(now) != blocks.get(i)) {
                takeBlocks(i, now, out);
            }
            if (LiveSection.biomes(now) != biomes.get(i)) {
                takeBiomes(i, now);
            }
        }
    }

    // Only what differs from the blocks the plugin saw is an edit.
    private void takeBlocks(int index, LevelChunkSection now, LevelAccess.SectionWrites out) {
        use();
        PalettedContainer<BlockState> made = LiveSection.states(now).copy();
        BlockPos corner = corner(index);
        byte[] seen = bytes(blocks.get(index).seen());
        byte[] wanted = bytes(made);
        LiveContainer<BlockState> live = blocks(index);
        live.show(made);
        blocks.set(index, live);
        LiveSection.setStates(now, live);
        if (!Arrays.equals(seen, wanted)) {
            level.releaseTiles(x, z, corner.getY());
            out.add(x, corner.getY() >> 4, z, seen, wanted);
        }
    }

    // The network form of blocks.
    private static byte[] bytes(PalettedContainer<BlockState> blocks) {
        ByteBuf out = Unpooled.buffer(blocks.getSerializedSize());
        blocks.write(new FriendlyByteBuf(out));
        return ByteBufUtil.getBytes(out);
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
