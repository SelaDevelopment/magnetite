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

    /** One entity as saved data. */
    final class Saved {

        private static final String RIDERS = "Passengers";

        final Map<String, Object> data;
        final Map<Integer, ItemStack> equipment = new LinkedHashMap<>();
        /** The entities that ride it. */
        final List<Saved> riders = new ArrayList<>();
        /** The entity it rides. */
        @Nullable Saved vehicle;
        /** The entity a region shows for it. */
        @Nullable GenEntity shown;
        boolean removed;

        /** Wraps saved data and the riders in it. */
        Saved(Map<String, Object> data) {
            this.data = data;
            if (!data.containsKey(RIDERS)) {
                return;
            }
            if (data.remove(RIDERS) instanceof List<?> list) {
                for (Object rider : list) {
                    if (rider instanceof Map<?, ?> tag) {
                        Map<String, Object> own = new LinkedHashMap<>();
                        tag.forEach((key, value) -> own.put(String.valueOf(key), value));
                        new Saved(own).ride(this);
                    }
                }
            }
        }

        /** Gets onto another entity. */
        void ride(Saved other) {
            vehicle = other;
            other.riders.add(this);
        }

        /** Gets off the entity it rides. */
        void leave() {
            if (vehicle != null) {
                vehicle.riders.remove(this);
                vehicle = null;
            }
        }

        /** Tells whether it rides an entity or one that carries it. */
        boolean rides(Saved other) {
            for (Saved on = vehicle; on != null; on = on.vehicle) {
                if (on == other) {
                    return true;
                }
            }
            return false;
        }

        /** Returns the lowest entity it rides or itself. */
        Saved root() {
            Saved on = this;
            while (on.vehicle != null) {
                on = on.vehicle;
            }
            return on;
        }

        /** Returns the saved data with the equipment and the riders. */
        Map<String, Object> whole() {
            return whole(null);
        }

        // Riders are saved where the entity below them stands.
        private Map<String, Object> whole(@Nullable Object at) {
            Map<String, Object> own = GeneratorHost.equipped(this);
            if (at == null && riders.isEmpty()) {
                return own;
            }
            Map<String, Object> out = new LinkedHashMap<>(own);
            if (at != null) {
                out.put("Pos", at);
            }
            if (!riders.isEmpty()) {
                List<Object> above = new ArrayList<>(riders.size());
                riders.forEach(rider -> above.add(rider.whole(out.get("Pos"))));
                out.put(RIDERS, above);
            }
            return out;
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

    /** What came with the blocks of a grown feature in one chunk. */
    record Held(int chunkX, int chunkZ, Extras extras) {
    }

    /** A grown feature. */
    record Growth(int mask, List<int[]> blocks, List<Held> held) {
    }

    /** Grows a vanilla configured feature such as a tree into the region being populated. */
    @Nullable Growth tree(int x, int y, int z, String feature, long seed);

    /** Grows a vanilla configured feature on a copy of the region and returns what it changed. */
    default @Nullable Growth treeChanges(int x, int y, int z, String feature, long seed) {
        return null;
    }

    /** Makes the entities that calls of region entities run on. */
    default HiddenEntities hidden() {
        return HiddenEntities.SERVER;
    }

    /** Schedules a tick of the block or the fluid a state holds. */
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

    /** Keeps everything in memory and grows no trees. */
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
