package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.inventory.TileInventories;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.world.KeyLootTable;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.block.BlockState;
import org.bukkit.block.data.BlockData;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.loot.LootTable;
import org.bukkit.persistence.PersistentDataContainer;
import org.jspecify.annotations.Nullable;

/** What the code of one block entity type sees of the state that holds it. */
public abstract class TileAccess {

    // Key of the plugin data in saved block entity data.
    private static final String PUBLIC_VALUES = "PublicBukkitValues";

    // Values of a state that are not part of the saved data.
    private final Map<String, Object> notes = new HashMap<>();
    private @Nullable MagnetitePersistentDataContainer container;

    /** Returns the state plugins hold. */
    protected abstract BlockState state();

    /** Returns the block entity data of the state, for callers that change it. */
    protected abstract Map<String, Object> data();

    /** Marks the data changed, so the next update writes it. */
    protected abstract void changed();

    /** Returns the block data of the state. */
    protected abstract BlockData block();

    /** Changes the block data of the state. */
    protected abstract void block(BlockData data);

    /** Returns the world of the state, or null without one. */
    protected abstract @Nullable World world();

    /** Returns the block x. */
    protected abstract int x();

    /** Returns the block y. */
    protected abstract int y();

    /** Returns the block z. */
    protected abstract int z();

    /** Tells whether the state belongs to a block in a world. */
    protected abstract boolean placed();

    /** Returns the Rust id of the world that live actions reach, minus one when there is none. */
    protected abstract int live();

    /** Returns the inventory of the block, or the one of the snapshot. */
    protected abstract @Nullable Inventory inventory(boolean snapshot);

    final Map<String, Object> notes() {
        return notes;
    }

    /** Copies the values that are not saved to the state of a copy. */
    public final void copyNotes(TileAccess to) {
        to.notes.putAll(notes);
    }

    /** Returns the plugin data of the block entity, saved in its PublicBukkitValues. */
    public final PersistentDataContainer container() {
        MagnetitePersistentDataContainer known = container;
        if (known != null) {
            return known;
        }
        MagnetitePersistentDataContainer fresh = data().get(PUBLIC_VALUES) instanceof Map<?, ?>
                ? MagnetitePersistentDataContainer.fromNbt(peek(PUBLIC_VALUES))
                : new MagnetitePersistentDataContainer();
        fresh.onChange(() -> {
            Map<String, Object> nbt = fresh.toNbt();
            put(PUBLIC_VALUES, nbt.isEmpty() ? null : nbt);
        });
        container = fresh;
        return fresh;
    }

    final void requirePlaced() {
        if (!placed()) {
            throw new IllegalStateException("The blockState must be placed to call this method");
        }
    }

    final Location location(int x, int y, int z) {
        return new Location(placed() ? world() : null, x, y, z);
    }

    /** Returns the path of the block key, such as chest. */
    final String path() {
        return block().getMaterial().getKey().getKey();
    }

    final void put(String key, @Nullable Object value) {
        if (value == null) {
            data().remove(key);
        } else {
            data().put(key, value);
        }
        changed();
    }

    final int number(String key, int fallback) {
        return data().get(key) instanceof Number n ? n.intValue() : fallback;
    }

    final long number(String key, long fallback) {
        return data().get(key) instanceof Number n ? n.longValue() : fallback;
    }

    final double number(String key, double fallback) {
        return data().get(key) instanceof Number n ? n.doubleValue() : fallback;
    }

    final boolean flag(String key, boolean fallback) {
        return data().get(key) instanceof Number n ? n.intValue() != 0 : fallback;
    }

    final void flag(String key, Object value) {
        put(key, (byte) ((Boolean) value ? 1 : 0));
    }

    final String text(String key) {
        return data().get(key) instanceof String s ? s : "";
    }

    final List<Object> list(String key) {
        return data().get(key) instanceof List<?> l ? new ArrayList<>(l) : new ArrayList<>();
    }

    /** Returns four numbers of an int array, zero where one is missing. */
    final int[] four(String key) {
        int[] out = new int[4];
        if (data().get(key) instanceof int[] saved) {
            System.arraycopy(saved, 0, out, 0, Math.min(saved.length, out.length));
        }
        return out;
    }

    /** Returns the compound under a key, made and kept when missing. */
    @SuppressWarnings("unchecked")
    final Map<String, Object> child(String key) {
        if (data().get(key) instanceof Map<?, ?> m) {
            return (Map<String, Object>) m;
        }
        Map<String, Object> made = Nbt.compound();
        data().put(key, made);
        return made;
    }

    /** Returns the compound under a key, empty and unconnected when missing. */
    @SuppressWarnings("unchecked")
    final Map<String, Object> peek(String key) {
        return data().get(key) instanceof Map<?, ?> m ? (Map<String, Object>) m : Nbt.compound();
    }

    final ItemStack item(String key) {
        ItemStack s = TileInventories.item(data().get(key));
        return s == null ? ItemStack.empty() : s;
    }

    final void item(String key, @Nullable ItemStack stack) {
        put(key, TileInventories.tag(stack));
    }

    static @Nullable LootTable table(@Nullable Object key) {
        NamespacedKey k = key instanceof String s ? NamespacedKey.fromString(s) : null;
        if (k == null) {
            return null;
        }
        LootTable known = Bukkit.getLootTable(k);
        return known != null ? known : new KeyLootTable(k);
    }

    static @Nullable String key(@Nullable LootTable table) {
        return table == null ? null : table.getKey().toString();
    }

    static int[] ints(UUID id) {
        long hi = id.getMostSignificantBits();
        long lo = id.getLeastSignificantBits();
        return new int[] {(int) (hi >> 32), (int) hi, (int) (lo >> 32), (int) lo};
    }

    static @Nullable UUID uuid(@Nullable Object tag) {
        if (!(tag instanceof int[] v) || v.length != 4) {
            return null;
        }
        return new UUID((long) v[0] << 32 | v[1] & 0xffffffffL, (long) v[2] << 32 | v[3] & 0xffffffffL);
    }

    static List<UUID> uuids(@Nullable Object tag) {
        List<UUID> out = new ArrayList<>();
        if (tag instanceof List<?> l) {
            for (Object o : l) {
                UUID id = uuid(o);
                if (id != null && !out.contains(id)) {
                    out.add(id);
                }
            }
        }
        return out;
    }

    static List<Object> uuidTags(Iterable<UUID> ids) {
        List<Object> out = new ArrayList<>();
        ids.forEach(id -> out.add(ints(id)));
        return out;
    }

    /** Returns the data of the block entity in the world now, or null without one. */
    final @Nullable Map<String, Object> now() {
        if (!placed() || live() < 0) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.BLOCK_ENTITY_GET, live(),
                new Wire.Writer().i32(x()).i32(y()).i32(z()).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        in.text();
        return Nbt.decodeCompound(in.bytes());
    }

    /** Starts the input of a live action. */
    final Wire.Writer action(TileAction action, int argument) {
        return new Wire.Writer().i32(action.ordinal()).i32(x()).i32(y()).i32(z()).i32(argument);
    }

    /** Throws in a limited region, where no block acts. */
    final void requireLive() {
        if (placed() && live() < 0) {
            throw new IllegalStateException("This operation is not supported during world generation");
        }
    }

    /** Runs a live action and returns its answer, or null when the block cannot act. */
    final Wire.@Nullable Reader act(Wire.Writer input) {
        requireLive();
        if (!placed()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.TILE_ACT, live(), input.toBytes());
        return r.ok() ? r.reader() : null;
    }

    /** Runs a live action that answers with one number. */
    final int act(TileAction action, int argument, int fallback) {
        Wire.Reader in = act(action(action, argument));
        return in == null ? fallback : in.i32();
    }
}
