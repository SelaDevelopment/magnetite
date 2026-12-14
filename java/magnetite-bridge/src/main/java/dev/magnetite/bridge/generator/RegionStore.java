package dev.magnetite.bridge.generator;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Where block populators keep block entities and entities of chunks not final yet. */
interface RegionStore {

    /** Block entity data a populator gave one block. */
    final class Tile {
        final String kind;
        Map<String, Object> data;
        ItemStack @Nullable [] items;

        /** Creates the data. */
        Tile(String kind, Map<String, Object> data, ItemStack @Nullable [] items) {
            this.kind = kind;
            this.data = data;
            this.items = items;
        }
    }

    /** One entity as saved data, with the equipment slots set since it was read. */
    final class Saved {
        final Map<String, Object> data;
        final Map<Integer, ItemStack> equipment = new LinkedHashMap<>();
        boolean removed;

        /** Wraps saved data. */
        Saved(Map<String, Object> data) {
            this.data = data;
        }
    }

    /** What one chunk holds. */
    final class Extras {
        /** Block entities by packed position. */
        final Map<Long, Tile> tiles = new LinkedHashMap<>();
        /** Entities in the chunk. */
        final List<Saved> entities = new ArrayList<>();
    }

    /** Reads what a chunk holds. */
    Extras read(int chunkX, int chunkZ);

    /** Replaces what a chunk holds. */
    void write(int chunkX, int chunkZ, Extras extras);

    /** What came with the blocks of a grown feature in one chunk, such as the bees of a nest. */
    record Held(int chunkX, int chunkZ, Extras extras) {
    }

    /** A grown feature, with one bit per changed chunk or with its blocks when it was captured. */
    record Growth(int mask, List<int[]> blocks, List<Held> held) {
    }

    /** Grows a vanilla configured feature such as a tree into the region being populated. */
    @Nullable Growth tree(int x, int y, int z, String feature, long seed);

    /** Grows a vanilla configured feature on a copy of the region and returns what it changed. */
    default @Nullable Growth treeChanges(int x, int y, int z, String feature, long seed) {
        return null;
    }

    /** Schedules a tick of the block or the fluid a state holds, due when the chunk starts ticking. */
    default void schedule(boolean fluid, int x, int y, int z, int state) {
    }

    /** Packs a block position. */
    static long key(int x, int y, int z) {
        return ((long) (x & 0x3FFFFFF) << 38) | ((long) (z & 0x3FFFFFF) << 12) | (y & 0xFFF);
    }

    /** Unpacks a block position. */
    static int[] unkey(long key) {
        return new int[] {(int) (key >> 38), (int) (key << 52 >> 52), (int) (key << 26 >> 38)};
    }

    /** Keeps everything in memory and grows no trees, for tests. */
    static RegionStore memory() {
        Map<Long, Extras> chunks = new HashMap<>();
        return new RegionStore() {
            @Override
            public Extras read(int chunkX, int chunkZ) {
                Extras e = chunks.get(((long) chunkX << 32) | (chunkZ & 0xFFFFFFFFL));
                Extras copy = new Extras();
                if (e != null) {
                    copy.tiles.putAll(e.tiles);
                    copy.entities.addAll(e.entities);
                }
                return copy;
            }

            @Override
            public void write(int chunkX, int chunkZ, Extras extras) {
                chunks.put(((long) chunkX << 32) | (chunkZ & 0xFFFFFFFFL), extras);
            }

            @Override
            public @Nullable Growth tree(int x, int y, int z, String feature, long seed) {
                return null;
            }
        };
    }
}
