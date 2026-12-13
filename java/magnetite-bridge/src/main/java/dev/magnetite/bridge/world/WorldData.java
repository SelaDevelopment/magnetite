package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.registry.KeyedProxyAccess;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Biome;
import org.jspecify.annotations.Nullable;

/** Biomes, light, heightmaps and block entities of a world, read through the host call. */
@SuppressWarnings({"deprecation", "removal"})
final class WorldData {

    // Table sub operation that lists the biome keys in network id order.
    private static final int TABLE_BIOMES = 0;
    // Light sub operations, read after the chunk position.
    private static final int LIGHT_SECTIONS = 0;
    private static final int LIGHT_HEIGHTMAPS = 1;
    private static final int LIGHT_BLOCKS = 2;

    private static volatile @Nullable List<NamespacedKey> biomeKeys;
    private static volatile @Nullable Map<NamespacedKey, Integer> biomeIds;

    private WorldData() {
    }

    /** A block entity with its type and saved data. */
    record Tile(int x, int y, int z, String kind, byte[] data) {
    }

    // Biome keys in network id order, read from Rust once.
    private static List<NamespacedKey> keys() {
        List<NamespacedKey> out = biomeKeys;
        if (out != null) {
            return out;
        }
        List<NamespacedKey> keys = new ArrayList<>();
        HostCall.Result r = HostCall.call(HostCall.TABLE, 0, new Wire.Writer().i32(TABLE_BIOMES).toBytes());
        if (!r.ok()) {
            return keys;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        Map<NamespacedKey, Integer> ids = new HashMap<>();
        for (int i = 0; i < n; i++) {
            NamespacedKey key = NamespacedKey.fromString(in.text());
            keys.add(key);
            if (key != null) {
                ids.put(key, i);
            }
        }
        biomeIds = ids;
        out = List.copyOf(keys.stream().map(k -> k == null ? NamespacedKey.minecraft("plains") : k).toList());
        biomeKeys = out;
        return out;
    }

    static int biomeId(Biome biome) {
        keys();
        Map<NamespacedKey, Integer> ids = biomeIds;
        Integer id = ids == null ? null : ids.get(biome.getKey());
        return id == null ? -1 : id;
    }

    /** Returns the id of a biome a plugin sets, which must be a real biome like on Paper. */
    static int settable(Biome biome) {
        int id = biomeId(biome);
        if (id < 0) {
            throw new IllegalArgumentException("Cannot set the biome to " + biome);
        }
        return id;
    }

    /** Returns the biome of a network id. */
    static @Nullable Biome biome(int id) {
        List<NamespacedKey> k = keys();
        if (id < 0 || id >= k.size()) {
            return null;
        }
        Biome biome = RegistryAccess.registryAccess().getRegistry(RegistryKey.BIOME).get(k.get(id));
        return biome != null ? biome : KeyedProxyAccess.customBiome();
    }

    /** Reads the biome ids of the blocks at positions. */
    static int[] biomeIds(MagnetiteWorld world, int[] positions) {
        int n = positions.length / 3;
        Wire.Writer w = new Wire.Writer().i32(n);
        for (int i = 0; i < n * 3; i++) {
            w.i32(positions[i]);
        }
        int[] out = new int[n];
        Arrays.fill(out, -1);
        HostCall.Result r = world.call(HostCall.BIOME_GET, w.toBytes(), positions);
        if (r.ok()) {
            Wire.Reader in = r.reader();
            int m = Math.min(in.i32(), n);
            for (int i = 0; i < m; i++) {
                out[i] = in.i32();
            }
        }
        return out;
    }

    /** Reads the block biomes of a whole chunk, null when it cannot load. */
    static @Nullable BiomeRuns chunkBiomes(MagnetiteWorld world, int chunkX, int chunkZ) {
        byte[] in = new Wire.Writer().i32(-1).i32(chunkX).i32(chunkZ).toBytes();
        HostCall.Result r = world.call(HostCall.BIOME_GET, in,
                new int[] {chunkX << 4, world.getMinHeight(), chunkZ << 4});
        return r.ok() ? BiomeRuns.read(r.reader()) : null;
    }

    /** Reads the biome stored for a block, like vanilla since 26.4. */
    static Biome biomeAt(MagnetiteWorld world, int x, int y, int z) {
        int clamped = Math.clamp(y, world.getMinHeight(), world.getMaxHeight() - 1);
        Biome biome = biome(biomeIds(world, new int[] {x, clamped, z})[0]);
        return biome != null ? biome : Biome.PLAINS;
    }

    /** Queues biome writes for the main window, one per block. */
    static void setBiomes(MagnetiteWorld world, int[] records) {
        int n = records.length / 4;
        if (n == 0) {
            return;
        }
        Wire.Writer w = new Wire.Writer().i32(n);
        for (int i = 0; i < n * 4; i++) {
            w.i32(records[i]);
        }
        HostCall.call(HostCall.BIOME_SET, world.rustId(), w.toBytes());
    }

    /** Reads the light at a block. */
    static int @Nullable [] light(MagnetiteWorld world, int x, int y, int z) {
        byte[] in = new Wire.Writer().i32(x >> 4).i32(z >> 4).i32(LIGHT_BLOCKS).i32(1).i32(x).i32(y).i32(z)
                .toBytes();
        HostCall.Result r = world.call(HostCall.LIGHT_GET, in, new int[] {x, y, z});
        if (!r.ok()) {
            return null;
        }
        Wire.Reader out = r.reader();
        int darken = out.i32();
        if (out.i32() < 1) {
            return null;
        }
        return new int[] {darken, out.i32(), out.i32()};
    }

    /** Reads the four vanilla heightmaps of a chunk, the first free height per column. */
    static int @Nullable [][] heightmaps(MagnetiteWorld world, int chunkX, int chunkZ) {
        byte[] in = new Wire.Writer().i32(chunkX).i32(chunkZ).i32(LIGHT_HEIGHTMAPS).toBytes();
        HostCall.Result r = world.call(HostCall.LIGHT_GET, in, new int[] {chunkX << 4, 0, chunkZ << 4});
        if (!r.ok()) {
            return null;
        }
        Wire.Reader out = r.reader();
        if (out.i32() != 4) {
            return null;
        }
        int[][] maps = new int[4][256];
        for (int[] map : maps) {
            for (int c = 0; c < 256; c++) {
                map[c] = out.i32();
            }
        }
        return maps;
    }

    /** Reads the light of every block section of a chunk. */
    static byte @Nullable [][] sectionLight(MagnetiteWorld world, int chunkX, int chunkZ) {
        byte[] in = new Wire.Writer().i32(chunkX).i32(chunkZ).i32(LIGHT_SECTIONS).toBytes();
        HostCall.Result r = world.call(HostCall.LIGHT_GET, in, new int[] {chunkX << 4, 0, chunkZ << 4});
        if (!r.ok()) {
            return null;
        }
        Wire.Reader out = r.reader();
        int n = out.i32();
        byte[][] layers = new byte[n * 2][];
        for (int i = 0; i < n * 2; i++) {
            layers[i] = out.bytes();
        }
        return layers;
    }

    /** Lists the block entities of a chunk with their saved data. */
    static List<Tile> blockEntities(MagnetiteWorld world, int chunkX, int chunkZ) {
        List<Tile> out = new ArrayList<>();
        byte[] in = new Wire.Writer().i32(chunkX).i32(chunkZ).toBytes();
        HostCall.Result r = world.call(HostCall.BLOCK_ENTITY_LIST, in, new int[] {chunkX << 4, 0, chunkZ << 4});
        if (!r.ok()) {
            return out;
        }
        Wire.Reader list = r.reader();
        int n = list.i32();
        for (int i = 0; i < n; i++) {
            out.add(new Tile(list.i32(), list.i32(), list.i32(), list.text(), list.bytes()));
        }
        return out;
    }
}
