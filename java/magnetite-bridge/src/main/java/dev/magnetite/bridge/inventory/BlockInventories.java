package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Arrays;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.jspecify.annotations.Nullable;

/** Inventories of container blocks, live mirrors of the block entity Items list in Rust. */
public final class BlockInventories {

    private BlockInventories() {
    }

    /** Reads and writes one container block through the host call. */
    private record Mirror(int world, int x, int y, int z) implements SlotStore.Mirror {

        @Override
        public byte @Nullable [][] read() {
            return read(SlotStore.Reach.CONTENTS, 0);
        }

        @Override
        public boolean lootable() {
            return true;
        }

        @Override
        public byte @Nullable [][] read(SlotStore.Reach reach, int slot) {
            HostCall.Result r = HostCall.call(HostCall.BLOCK_ITEMS, world,
                    new Wire.Writer().i32(x).i32(y).i32(z).i32(reach.code()).i32(slot).toBytes());
            if (!r.ok()) {
                return null;
            }
            Wire.Reader in = r.reader();
            in.text();
            int count = in.i32();
            byte[][] out = new byte[count][];
            for (int i = 0; i < count; i++) {
                out[i] = in.bytes();
            }
            return out;
        }

        @Override
        public void write(int slot, byte[] item) {
            HostCall.call(HostCall.BLOCK_SLOT_SET, world,
                    new Wire.Writer().i32(x).i32(y).i32(z).i32(slot).bytes(item).toBytes());
        }
    }

    /** The slots of one half of a double chest, or all of a single one. */
    private record Half(Mirror all, boolean left) implements SlotStore.Mirror {

        private static final int SIZE = 27;

        private byte @Nullable [][] own(byte @Nullable [][] slots) {
            if (slots == null || slots.length <= SIZE) {
                return slots;
            }
            return left ? Arrays.copyOfRange(slots, SIZE, slots.length) : Arrays.copyOf(slots, SIZE);
        }

        // Counted only while the other half is there.
        private int first() {
            byte[][] slots = left ? all.read() : null;
            return slots != null && slots.length > SIZE ? SIZE : 0;
        }

        @Override
        public byte @Nullable [][] read() {
            return own(all.read());
        }

        @Override
        public boolean lootable() {
            return true;
        }

        @Override
        public byte @Nullable [][] read(SlotStore.Reach reach, int slot) {
            return own(all.read(reach, reach == SlotStore.Reach.SLOT ? slot + first() : slot));
        }

        @Override
        public void write(int slot, byte[] item) {
            all.write(slot + first(), item);
        }
    }

    /** Opens the inventory of one chest block, the left half holds the second part of a double chest. */
    static Inventory half(int world, int x, int y, int z, boolean left, @Nullable InventoryHolder holder) {
        return new MagnetiteInventory(holder, InventoryType.CHEST,
                new SlotStore(Half.SIZE, new Half(new Mirror(world, x, y, z), left)));
    }

    /** Returns the inventory type of a container block entity, null for other block entities. */
    static @Nullable InventoryType typeOf(String kind) {
        return switch (kind.replace("minecraft:", "")) {
            case "chest", "trapped_chest" -> InventoryType.CHEST;
            case "barrel" -> InventoryType.BARREL;
            case "furnace" -> InventoryType.FURNACE;
            case "blast_furnace" -> InventoryType.BLAST_FURNACE;
            case "smoker" -> InventoryType.SMOKER;
            case "hopper" -> InventoryType.HOPPER;
            case "dispenser" -> InventoryType.DISPENSER;
            case "dropper" -> InventoryType.DROPPER;
            case "shulker_box" -> InventoryType.SHULKER_BOX;
            case "brewing_stand" -> InventoryType.BREWING;
            case "crafter" -> InventoryType.CRAFTER;
            case "chiseled_bookshelf" -> InventoryType.CHISELED_BOOKSHELF;
            case "decorated_pot" -> InventoryType.DECORATED_POT;
            case "jukebox" -> InventoryType.JUKEBOX;
            case "lectern" -> InventoryType.LECTERN;
            case "shelf" -> InventoryType.SHELF;
            default -> null;
        };
    }

    /** Opens the inventory of a container block. */
    public static @Nullable Inventory of(int world, int x, int y, int z, @Nullable InventoryHolder holder) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.BLOCK_ITEMS, world, new Wire.Writer().i32(x).i32(y).i32(z).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        String kind = in.text();
        int size = in.i32();
        InventoryType type = typeOf(kind);
        return new MagnetiteInventory(holder, type == null ? InventoryType.CHEST : type,
                new SlotStore(size, new Mirror(world, x, y, z)));
    }
}
