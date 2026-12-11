package dev.magnetite.bridge.inventory;

import java.util.Arrays;
import java.util.HashMap;
import java.util.ListIterator;
import java.util.Objects;
import org.bukkit.Material;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Slot storage shared by the inventories. */
final class SlotStore {

    /** A Rust container this store mirrors. */
    interface Mirror {
        /** Reads every slot. */
        byte @Nullable [][] read();

        /** Writes one slot. */
        void write(int slot, byte[] item);
    }

    private final @Nullable ItemStack[] slots;
    private final @Nullable Mirror mirror;
    // Bytes last read from or sent to Rust, and slots Java set since the last send.
    private final byte[][] wire;
    private final boolean[] touched;
    private int maxStack = 99;

    SlotStore(int size) {
        this(size, null);
    }

    SlotStore(int size, @Nullable Mirror mirror) {
        this.slots = new ItemStack[size];
        this.mirror = mirror;
        this.wire = new byte[size][];
        Arrays.fill(wire, new byte[0]);
        this.touched = new boolean[size];
    }

    // Takes slots Rust changed, then sends what Java changed.
    private void pull() {
        Mirror m = mirror;
        if (m == null) {
            return;
        }
        byte[][] now = m.read();
        if (now != null) {
            for (int i = 0; i < slots.length && i < now.length; i++) {
                if (!Arrays.equals(now[i], wire[i])) {
                    slots[i] = ItemCodec.decode(now[i]);
                    wire[i] = now[i];
                    touched[i] = false;
                }
            }
        }
        push();
    }

    // Sends slots set by Java and edits of handed out stacks. Unknown items stay untouched.
    private void push() {
        Mirror m = mirror;
        if (m == null) {
            return;
        }
        for (int i = 0; i < slots.length; i++) {
            if (slots[i] == null && !touched[i]) {
                continue;
            }
            byte[] bytes = ItemCodec.encode(slots[i]);
            touched[i] = false;
            if (!Arrays.equals(bytes, wire[i])) {
                m.write(i, bytes);
                wire[i] = bytes;
            }
        }
    }

    private void put(int index, @Nullable ItemStack stack) {
        slots[index] = stack;
        touched[index] = true;
    }

    synchronized int size() {
        return slots.length;
    }

    synchronized int maxStack() {
        return maxStack;
    }

    synchronized void maxStack(int size) {
        maxStack = size;
    }

    private static boolean empty(@Nullable ItemStack stack) {
        return stack == null || stack.getType().isAir() || stack.getAmount() <= 0;
    }

    private @Nullable ItemStack slot(int index) {
        ItemStack stack = slots[Objects.checkIndex(index, slots.length)];
        return empty(stack) ? null : stack;
    }

    synchronized @Nullable ItemStack get(int index) {
        pull();
        return slot(index);
    }

    synchronized void set(int index, @Nullable ItemStack stack) {
        Objects.checkIndex(index, slots.length);
        pull();
        put(index, empty(stack) ? null : Objects.requireNonNull(stack).clone());
        push();
    }

    synchronized @Nullable ItemStack[] contents(int from, int to) {
        pull();
        ItemStack[] out = new ItemStack[to - from];
        for (int i = from; i < to; i++) {
            out[i - from] = slot(i);
        }
        return out;
    }

    synchronized void setContents(int from, int to, @Nullable ItemStack[] items) {
        if (items.length > to - from) {
            throw new IllegalArgumentException("Invalid inventory size, expected " + (to - from) + " or less");
        }
        pull();
        for (int i = from; i < to; i++) {
            ItemStack stack = i - from < items.length ? items[i - from] : null;
            put(i, empty(stack) ? null : Objects.requireNonNull(stack).clone());
        }
        push();
    }

    synchronized void clear() {
        pull();
        for (int i = 0; i < slots.length; i++) {
            put(i, null);
        }
        push();
    }

    synchronized boolean isEmpty() {
        pull();
        for (ItemStack stack : slots) {
            if (!empty(stack)) {
                return false;
            }
        }
        return true;
    }

    synchronized int firstEmpty(int to) {
        pull();
        for (int i = 0; i < to; i++) {
            if (empty(slots[i])) {
                return i;
            }
        }
        return -1;
    }

    synchronized int first(Material material) {
        pull();
        for (int i = 0; i < slots.length; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && Objects.requireNonNull(stack).getType() == material) {
                return i;
            }
        }
        return -1;
    }

    synchronized int first(ItemStack item, boolean withAmount) {
        pull();
        for (int i = 0; i < slots.length; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && (withAmount ? item.equals(stack) : item.isSimilar(stack))) {
                return i;
            }
        }
        return -1;
    }

    synchronized boolean contains(Material material, int amount) {
        pull();
        int found = 0;
        for (ItemStack stack : slots) {
            if (!empty(stack) && Objects.requireNonNull(stack).getType() == material) {
                found += stack.getAmount();
            }
        }
        return found >= amount;
    }

    synchronized boolean containsSimilar(ItemStack item, int amount) {
        pull();
        int found = 0;
        for (ItemStack stack : slots) {
            if (!empty(stack) && item.isSimilar(stack)) {
                found += Objects.requireNonNull(stack).getAmount();
            }
        }
        return found >= amount;
    }

    synchronized int countEqual(ItemStack item) {
        pull();
        int found = 0;
        for (ItemStack stack : slots) {
            if (!empty(stack) && item.equals(stack)) {
                found++;
            }
        }
        return found;
    }

    synchronized HashMap<Integer, ItemStack> all(Material material) {
        pull();
        HashMap<Integer, ItemStack> out = new HashMap<>();
        for (int i = 0; i < slots.length; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && Objects.requireNonNull(stack).getType() == material) {
                out.put(i, stack);
            }
        }
        return out;
    }

    synchronized HashMap<Integer, ItemStack> all(@Nullable ItemStack item) {
        HashMap<Integer, ItemStack> out = new HashMap<>();
        if (item == null) {
            return out;
        }
        pull();
        for (int i = 0; i < slots.length; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && item.equals(stack)) {
                out.put(i, Objects.requireNonNull(stack));
            }
        }
        return out;
    }

    synchronized void remove(Material material) {
        pull();
        for (int i = 0; i < slots.length; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && Objects.requireNonNull(stack).getType() == material) {
                put(i, null);
            }
        }
        push();
    }

    synchronized void remove(ItemStack item) {
        pull();
        for (int i = 0; i < slots.length; i++) {
            if (!empty(slots[i]) && item.equals(slots[i])) {
                put(i, null);
            }
        }
        push();
    }

    // Merges into similar stacks first, then fills empty slots, returning what did not fit.
    synchronized HashMap<Integer, ItemStack> add(int to, ItemStack... items) {
        pull();
        HashMap<Integer, ItemStack> leftover = new HashMap<>();
        for (int index = 0; index < items.length; index++) {
            ItemStack item = Objects.requireNonNull(items[index], "Item cannot be null");
            int remaining = item.getAmount();
            int limit = Math.min(maxStack, item.getMaxStackSize());
            for (int i = 0; i < to && remaining > 0; i++) {
                ItemStack stack = slots[i];
                if (!empty(stack) && item.isSimilar(stack) && Objects.requireNonNull(stack).getAmount() < limit) {
                    int moved = Math.min(limit - stack.getAmount(), remaining);
                    stack.setAmount(stack.getAmount() + moved);
                    touched[i] = true;
                    remaining -= moved;
                }
            }
            for (int i = 0; i < to && remaining > 0; i++) {
                if (empty(slots[i])) {
                    int moved = Math.min(limit, remaining);
                    ItemStack placed = item.clone();
                    placed.setAmount(moved);
                    put(i, placed);
                    remaining -= moved;
                }
            }
            if (remaining > 0) {
                ItemStack rest = item.clone();
                rest.setAmount(remaining);
                leftover.put(index, rest);
            }
        }
        push();
        return leftover;
    }

    synchronized HashMap<Integer, ItemStack> removeSimilar(ItemStack... items) {
        pull();
        HashMap<Integer, ItemStack> leftover = new HashMap<>();
        for (int index = 0; index < items.length; index++) {
            ItemStack item = Objects.requireNonNull(items[index], "Item cannot be null");
            int remaining = item.getAmount();
            for (int i = 0; i < slots.length && remaining > 0; i++) {
                ItemStack stack = slots[i];
                if (!empty(stack) && item.isSimilar(stack)) {
                    int taken = Math.min(Objects.requireNonNull(stack).getAmount(), remaining);
                    remaining -= taken;
                    if (taken == stack.getAmount()) {
                        put(i, null);
                    } else {
                        stack.setAmount(stack.getAmount() - taken);
                        touched[i] = true;
                    }
                }
            }
            if (remaining > 0) {
                ItemStack rest = item.clone();
                rest.setAmount(remaining);
                leftover.put(index, rest);
            }
        }
        push();
        return leftover;
    }

    ListIterator<ItemStack> iterator(int start) {
        return Arrays.asList(contents(0, size())).listIterator(start);
    }
}
