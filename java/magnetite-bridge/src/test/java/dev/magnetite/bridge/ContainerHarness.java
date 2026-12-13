package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.inventory.BlockInventories;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.ThingInventories;
import java.lang.reflect.Field;
import java.util.ListIterator;
import org.bukkit.Material;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;

/** Which inventory methods roll the loot of a container that was never opened, against a fake host. */
final class ContainerHarness {

    private static final int SIZE = 27;
    private static final int CART = 900;
    // The first kind of container read that rolls a single block, as jvm-abi.md lists them.
    private static final int EMPTY = 2;

    private byte[][] slots = new byte[SIZE][0];
    private boolean sealed = true;
    private Inventory box;

    /** Runs the checks on the Server thread. */
    static void run(HookEventHarness.OnServer server) throws Exception {
        Field current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        Object previous = current.get(null);
        current.set(null, MenuViewHarness.withHostCall((NativeTable) previous));
        ContainerHarness h = new ContainerHarness();
        FakeRust.containers = h::answer;
        try {
            server.run(() -> {
                h.wholeContentsLeaveTheLootAlone();
                h.slotsAndEmptyChecksRoll();
                h.writesReplaceWhatRolled();
                h.addedItemsMeetTheLoot();
                h.removedItemsMeetTheLoot();
                h.aWalkReadsSlotBySlot();
                h.vehiclesRollOnSlotsOnly();
                return null;
            });
        } finally {
            current.set(null, previous);
            FakeRust.containers = (op, request) -> null;
        }
    }

    // A container whose loot, a jukebox in slot zero and ten stone in slot five, waits for slot access.
    private byte[] answer(int op, Wire.Reader request) {
        if (op == HostCall.THING_ITEMS) {
            assertEquals(CART, request.i32());
            int sub = request.i32();
            if (sub == 1) {
                slots[request.i32()] = request.bytes();
                return new byte[0];
            }
            return read(new Wire.Writer(), sub == 2);
        }
        for (int at = 0; at < 3; at++) {
            assertEquals(at + 1, request.i32());
        }
        if (op == HostCall.BLOCK_SLOT_SET) {
            slots[request.i32()] = request.bytes();
            return new byte[0];
        }
        int how = request.hasMore() ? request.i32() : 0;
        return read(new Wire.Writer().text("minecraft:chest"), how >= EMPTY);
    }

    private byte[] read(Wire.Writer out, boolean rolls) {
        if (rolls && sealed) {
            sealed = false;
            fill(0, ItemStack.of(Material.JUKEBOX));
            fill(5, ItemStack.of(Material.STONE, 10));
        }
        out.i32(SIZE);
        for (byte[] slot : slots) {
            out.bytes(slot);
        }
        return out.toBytes();
    }

    // Loot only lands in free slots.
    private void fill(int slot, ItemStack item) {
        if (slots[slot].length == 0) {
            slots[slot] = ItemCodec.encode(item);
        }
    }

    private void seal() {
        slots = new byte[SIZE][0];
        sealed = true;
        box = BlockInventories.of(0, 1, 2, 3, null);
        assertTrue(sealed, "opening the view of a block rolls nothing");
    }

    private int amount(int slot) {
        ItemStack item = ItemCodec.decode(slots[slot]);
        return item == null ? 0 : item.getAmount();
    }

    private void wholeContentsLeaveTheLootAlone() {
        seal();
        assertArrayEquals(new ItemStack[SIZE], box.getContents());
        assertArrayEquals(new ItemStack[SIZE], box.getStorageContents());
        assertEquals(0, box.firstEmpty());
        assertEquals(-1, box.first(Material.JUKEBOX));
        assertEquals(-1, box.first(ItemStack.of(Material.JUKEBOX)));
        assertFalse(box.contains(Material.JUKEBOX));
        assertFalse(box.containsAtLeast(ItemStack.of(Material.JUKEBOX), 1));
        assertTrue(box.all(Material.JUKEBOX).isEmpty());
        box.remove(Material.JUKEBOX);
        assertEquals(1, box.removeItem(ItemStack.of(Material.JUKEBOX)).size());
        assertTrue(box.iterator().hasNext());
        assertTrue(sealed);
    }

    private void slotsAndEmptyChecksRoll() {
        seal();
        assertNull(box.getItem(3));
        assertFalse(sealed);
        assertEquals(Material.JUKEBOX, box.getItem(0).getType());
        assertEquals(10, box.getContents()[5].getAmount());
        seal();
        assertFalse(box.isEmpty());
        assertFalse(sealed);
    }

    private void writesReplaceWhatRolled() {
        seal();
        box.setItem(5, ItemStack.of(Material.GOLD_BLOCK, 2));
        assertEquals(1, amount(0));
        assertEquals(2, amount(5));
        seal();
        box.clear();
        assertFalse(sealed);
        assertEquals(0, amount(0) + amount(5));
        seal();
        box.setContents(new ItemStack[] {null, ItemStack.of(Material.STONE, 3)});
        assertFalse(sealed);
        assertEquals(0, amount(0) + amount(5));
        assertEquals(3, amount(1));
    }

    private void addedItemsMeetTheLoot() {
        seal();
        assertTrue(box.addItem(ItemStack.of(Material.STONE, 70)).isEmpty());
        // The first stack replaces the jukebox, the rest joins the stone that rolled.
        assertEquals(Material.STONE, box.getItem(0).getType());
        assertEquals(64, amount(0));
        assertEquals(16, amount(5));
        assertEquals(0, amount(1));
    }

    private void removedItemsMeetTheLoot() {
        seal();
        slots[9] = ItemCodec.encode(ItemStack.of(Material.STONE, 4));
        assertTrue(box.removeItem(ItemStack.of(Material.STONE, 8)).isEmpty());
        assertEquals(6, amount(5) + amount(9));
        seal();
        slots[9] = ItemCodec.encode(ItemStack.of(Material.STONE, 4));
        box.remove(Material.STONE);
        assertEquals(0, amount(9));
        assertEquals(10, amount(5));
    }

    private void aWalkReadsSlotBySlot() {
        seal();
        ListIterator<ItemStack> walk = box.iterator();
        assertThrows(IllegalStateException.class, () -> walk.set(null));
        assertTrue(sealed);
        assertEquals(Material.JUKEBOX, walk.next().getType());
        walk.set(ItemStack.of(Material.STONE, 7));
        assertEquals(7, amount(0));
        assertNull(walk.next());
        assertEquals(1, walk.previousIndex());
        assertNull(walk.previous());
        assertEquals(7, walk.previous().getAmount());
        assertFalse(walk.hasPrevious());
        assertThrows(UnsupportedOperationException.class, walk::remove);
        int steps = 0;
        while (walk.hasNext()) {
            walk.next();
            steps++;
        }
        assertEquals(SIZE, steps);
    }

    private void vehiclesRollOnSlotsOnly() {
        seal();
        box = ThingInventories.of(CART, null, InventoryType.CHEST);
        assertTrue(box.isEmpty());
        assertArrayEquals(new ItemStack[SIZE], box.getContents());
        assertTrue(sealed);
        assertEquals(10, box.getItem(5).getAmount());
        assertFalse(box.isEmpty());
    }
}
