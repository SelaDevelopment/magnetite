package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.plugin.MagnetitePluginManager;
import dev.magnetite.bridge.world.MagnetiteStructure;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.block.BlockState;
import org.bukkit.entity.Entity;
import org.bukkit.event.world.AsyncStructureGenerateEvent;
import org.bukkit.event.world.AsyncStructureSpawnEvent;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.structure.Structure;
import org.bukkit.util.BoundingBox;
import org.jspecify.annotations.Nullable;

/** Runs the events of structures that world generation makes. */
public final class StructureWatch {

    private static final int REFUSED = 0;
    private static final int KEPT = 1;
    private static final int CHANGED = 2;

    // Placements whose transformers run once the blocks are known.
    private static final Map<Integer, AsyncStructureGenerateEvent> OPEN = new ConcurrentHashMap<>();
    private static final AtomicInteger TOKENS = new AtomicInteger();

    private StructureWatch() {
    }

    // A structure in a chunk as Rust describes it.
    private record Site(@Nullable Structure structure, int chunkX, int chunkZ, BoundingBox box) {

        static Site read(Wire.Reader in) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            Structure structure = key == null ? null : RegistryAccess.registryAccess().getRegistry(RegistryKey.STRUCTURE).get(key);
            return new Site(structure, in.i32(), in.i32(),
                    new BoundingBox(in.i32(), in.i32(), in.i32(), in.i32(), in.i32(), in.i32()));
        }
    }

    /** Fires the event of a fresh structure start. Returns false when it may not stay. */
    public static boolean spawns(MagnetitePluginManager plugins, MagnetiteWorld world, Wire.Reader in) {
        Site site = Site.read(in);
        if (site.structure() == null) {
            return true;
        }
        AsyncStructureSpawnEvent event = new AsyncStructureSpawnEvent(world, site.structure(), site.box(),
                site.chunkX(), site.chunkZ());
        plugins.callEventAnyThread(event);
        return !event.isCancelled();
    }

    /** Fires the event of a structure that goes into a chunk. Returns a token when transformers wait for the blocks. */
    public static int generates(MagnetitePluginManager plugins, MagnetiteWorld world, Wire.Reader in) {
        Site site = Site.read(in);
        boolean command = in.i32() != 0;
        if (site.structure() == null) {
            return 0;
        }
        AsyncStructureGenerateEvent event = new AsyncStructureGenerateEvent(world, !Bukkit.isPrimaryThread(),
                command ? AsyncStructureGenerateEvent.Cause.COMMAND : AsyncStructureGenerateEvent.Cause.WORLD_GENERATION,
                site.structure(), site.box(), site.chunkX(), site.chunkZ());
        plugins.callEvent(event);
        if (event.getBlockTransformers().isEmpty() && event.getEntityTransformers().isEmpty()) {
            return 0;
        }
        int token = TOKENS.updateAndGet(t -> t == Integer.MAX_VALUE ? 1 : t + 1);
        OPEN.put(token, event);
        return token;
    }

    /** Runs the transformers of a placement over its blocks and entities. */
    public static byte[] transform(MagnetiteWorld world, Wire.Reader in) {
        AsyncStructureGenerateEvent event = OPEN.remove(in.i32());
        int chunkX = in.i32();
        int chunkZ = in.i32();
        int minY = in.i32();
        int[] states = new int[in.i32()];
        for (int i = 0; i < states.length; i++) {
            states[i] = in.i32();
        }
        int[][] blocks = new int[in.i32()][];
        for (int i = 0; i < blocks.length; i++) {
            blocks[i] = new int[] {in.i32(), in.i32(), in.i32(), in.i32()};
        }
        RegionStore.Extras extras = GeneratorHost.extras(in);
        if (event == null) {
            return new byte[0];
        }
        RegionStore.Extras left = new RegionStore.Extras();
        left.tiles.putAll(extras.tiles);
        for (int[] b : blocks) {
            left.tiles.remove(RegionStore.key(b[0], b[1], b[2]));
        }
        RegionStore store = RegionStore.memory();
        store.write(chunkX, chunkZ, left);
        GenLimitedRegion region = new GenLimitedRegion(world, chunkX, chunkZ, minY, minY + states.length / 256,
                new Lent(world, chunkX, chunkZ, minY, states), BlockMapper.GAME, BiomeMapper.GAME, store, 0);
        List<RegionStore.Saved> changed = new ArrayList<>();
        int[] fates = new int[extras.entities.size()];
        try {
            for (int[] b : blocks) {
                BlockState placed = GenBlockState.of(region, b[0], b[1], b[2], b[3],
                        extras.tiles.get(RegionStore.key(b[0], b[1], b[2])));
                region.setBlockState(b[0], b[1], b[2], MagnetiteStructure.transform(region, b[0], b[1], b[2], placed,
                        region.getBlockState(b[0], b[1], b[2]), event.getBlockTransformers().values()));
            }
            for (int i = 0; i < fates.length; i++) {
                RegionStore.Saved saved = extras.entities.get(i);
                byte[] before = Nbt.encode(saved.data);
                Entity entity = GenEntity.of(region, saved);
                boolean kept = entity == null
                        || MagnetiteStructure.allowed(region, entity, event.getEntityTransformers().values());
                if (kept && saved.equipment.isEmpty() && Arrays.equals(before, Nbt.encode(saved.data))) {
                    fates[i] = KEPT;
                } else if (kept) {
                    fates[i] = CHANGED;
                    changed.add(saved);
                } else {
                    fates[i] = REFUSED;
                }
            }
        } finally {
            region.breakLink();
        }
        RegionStore.Extras result = store.read(chunkX, chunkZ);
        result.entities.addAll(0, changed);
        Wire.Writer w = new Wire.Writer().i32(states.length);
        for (int state : states) {
            w.i32(state);
        }
        for (int fate : fates) {
            w.i32(fate);
        }
        GeneratorHost.writeExtras(w, result);
        return w.toBytes();
    }

    /** The chunk a structure is placed into. */
    private record Lent(MagnetiteWorld world, int chunkX, int chunkZ, int minY, int[] states)
            implements GenLimitedRegion.ChunkIo {

        private static final int CENTER = 4;

        @Override
        public int[] states(int index) {
            return index == CENTER ? states : new int[0];
        }

        // Structures come before any biome change so the provider knows them.
        @Override
        public int[] biomes(int index) {
            BiomeProvider own = world.getBiomeProvider();
            BiomeProvider provider = own == null ? world.vanillaBiomeProvider() : own;
            int[] out = new int[index == CENTER ? states.length : 0];
            for (int i = 0; i < out.length; i++) {
                int x = i & 15;
                int z = i >> 4 & 15;
                int y = i >> 8;
                int corner = ((y & ~3) << 4 | z & ~3) << 4 | x & ~3;
                out[i] = corner < i ? out[corner] : BiomeMapper.GAME.id(
                        provider.getBiome(world, (chunkX << 4) + x, minY + y, (chunkZ << 4) + z));
            }
            return out;
        }

        // The region writes into the states themselves.
        @Override
        public void putStates(int index, int[] changed) {
        }

        @Override
        public void putBiomes(int index, int[] changed) {
            throw new UnsupportedOperationException("A structure transformer cannot change biomes");
        }
    }
}
