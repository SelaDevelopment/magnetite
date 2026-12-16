package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.jspecify.annotations.Nullable;

/** Inventories of minecarts and boats with a chest or hopper. */
public final class ThingInventories {

    private ThingInventories() {
    }

    /** Reads and writes the slots of one entity. */
    private record Mirror(int id) implements SlotStore.Mirror {

        @Override
        public MenuPlace place() {
            return MenuPlace.entity(id);
        }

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
            // Only slot access rolls the loot of a vehicle.
            boolean rolls = reach == SlotStore.Reach.SLOT || reach == SlotStore.Reach.EVERY;
            HostCall.Result r = HostCall.call(HostCall.THING_ITEMS, 0,
                    new Wire.Writer().i32(id).i32(rolls ? 2 : 0).toBytes());
            if (!r.ok()) {
                return null;
            }
            Wire.Reader in = r.reader();
            int count = in.i32();
            byte[][] out = new byte[count][];
            for (int i = 0; i < count; i++) {
                out[i] = in.bytes();
            }
            return out;
        }

        @Override
        public void write(int slot, byte[] item) {
            HostCall.call(HostCall.THING_ITEMS, 0, new Wire.Writer().i32(id).i32(1).i32(slot).bytes(item).toBytes());
        }
    }

    /** Opens the inventory of an entity with slots. */
    public static @Nullable Inventory of(int id, InventoryHolder holder, InventoryType type) {
        if (!HostCall.available()) {
            return null;
        }
        Mirror mirror = new Mirror(id);
        byte[][] slots = mirror.read();
        if (slots == null) {
            return null;
        }
        return new MagnetiteInventory(holder, type, new SlotStore(slots.length, mirror));
    }
}
