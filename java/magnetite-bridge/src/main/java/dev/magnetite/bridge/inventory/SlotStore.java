package dev.magnetite.bridge.inventory;

import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.ListIterator;
import java.util.NoSuchElementException;
import java.util.Objects;
import java.util.function.Predicate;
import java.util.stream.IntStream;
import org.bukkit.Material;
import org.bukkit.entity.HumanEntity;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Slot storage shared by the inventories. */
final class SlotStore {

    /** How a method reads a container. */
    enum Reach {
        /** Every slot as stored. */
        CONTENTS(1),
        /** Whether anything is inside. */
        EMPTY(2),
        /** The half that holds it rolls. */
        SLOT(3),
        /** Every slot one by one. */
        EVERY(4);

        private final int code;

        Reach(int code) {
            this.code = code;
        }

        /** Returns the number Rust knows this reach by. */
        int code() {
            return code;
        }
    }

    /** A Rust container this store mirrors. */
    interface Mirror {
        /** Reads every slot. */
        byte @Nullable [][] read();

        /** Reads every slot after the loot a method of that reach rolls. */
        default byte @Nullable [][] read(Reach reach, int slot) {
            return read();
        }

        /** Returns whether the container may hold loot that was never rolled. */
        default boolean lootable() {
            return false;
        }

        /** Writes one slot. */
        void write(int slot, byte[] item);

        /** Returns the block or entity with an own menu for these slots. */
        default @Nullable MenuPlace place() {
            return null;
        }

        /** Returns the people looking at slots that only one menu shows. */
        default List<HumanEntity> watchers() {
            return List.of();
        }
    }

    private final @Nullable ItemStack[] slots;
    private final @Nullable Mirror mirror;
    // Bytes last read from or sent to Rust.
    private final byte[][] wire;
    private final boolean[] touched;
    private int maxStack = 99;
    // Slots the bulk methods look at.
    private int counted;

    SlotStore(int size) {
        this(size, null);
    }

    SlotStore(int size, @Nullable Mirror mirror) {
        this.slots = new ItemStack[size];
        this.counted = size;
        this.mirror = mirror;
        this.wire = new byte[size][];
        Arrays.fill(wire, new byte[0]);
        this.touched = new boolean[size];
    }

    // Takes slots Rust changed.
    private void pull(Reach reach, int slot) {
        Mirror m = mirror;
        if (m == null) {
            return;
        }
        byte[][] now = m.read(reach, slot);
        if (now != null) {
            for (int i = 0; i < slots.length && i < now.length; i++) {
                if (!Arrays.equals(now[i], wire[i])) {
                    keep(i, ItemCodec.decode(now[i]));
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
        keep(index, stack);
        touched[index] = true;
    }

    // Edits of a stack in a slot reach Rust at once.
    private void keep(int index, @Nullable ItemStack stack) {
        slots[index] = stack;
        if (mirror != null && stack instanceof MagnetiteItemStack kept) {
            kept.keptBy(() -> edited(index, kept));
        }
    }

    private synchronized void edited(int index, MagnetiteItemStack stack) {
        // A stack that left its slot no longer changes it.
        if (slots[index] == stack) {
            pull(Reach.CONTENTS, index);
        }
    }

    @Nullable MenuPlace place() {
        Mirror m = mirror;
        return m == null ? null : m.place();
    }

    /** Returns every slot encoded. Null when the container is gone. */
    synchronized byte @Nullable [][] encoded() {
        Mirror m = mirror;
        if (m != null) {
            if (m.read() == null) {
                return null;
            }
            pull(Reach.CONTENTS, 0);
        }
        byte[][] out = new byte[slots.length][];
        for (int i = 0; i < out.length; i++) {
            out[i] = m != null && slots[i] == null ? wire[i] : ItemCodec.encode(slots[i]);
        }
        return out;
    }

    /** Puts an encoded stack into a slot. */
    synchronized void take(int index, byte[] item) {
        pull(Reach.SLOT, index);
        put(index, ItemCodec.decode(item));
        push();
    }

    synchronized int size() {
        return slots.length;
    }

    synchronized int counted() {
        return counted;
    }

    /** Leaves the slots from this one on out of the bulk methods. */
    synchronized void counted(int slots) {
        counted = slots;
    }

    List<HumanEntity> watchers() {
        Mirror m = mirror;
        return m == null ? List.of() : m.watchers();
    }

    synchronized int maxStack() {
        return maxStack;
    }

    synchronized void maxStack(int size) {
        maxStack = size;
    }

    private List<@Nullable ItemStack> counting() {
        return Arrays.asList(slots).subList(0, counted);
    }

    private static boolean empty(@Nullable ItemStack stack) {
        return stack == null || stack.getType().isAir() || stack.getAmount() <= 0;
    }

    private @Nullable ItemStack slot(int index) {
        ItemStack stack = slots[index];
        return empty(stack) ? null : stack;
    }

    private void check(int index) {
        if (index < 0 || index >= slots.length) {
            throw new ArrayIndexOutOfBoundsException("Index " + index + " out of bounds for length " + slots.length);
        }
    }

    synchronized @Nullable ItemStack get(int index) {
        check(index);
        pull(Reach.SLOT, index);
        return slot(index);
    }

    synchronized void set(int index, @Nullable ItemStack stack) {
        check(index);
        pull(Reach.SLOT, index);
        put(index, empty(stack) ? null : Objects.requireNonNull(stack).clone());
        push();
    }

    synchronized @Nullable ItemStack[] contents(int from, int to) {
        pull(Reach.CONTENTS, 0);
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
        pull(Reach.EVERY, 0);
        for (int i = from; i < to; i++) {
            ItemStack stack = i - from < items.length ? items[i - from] : null;
            put(i, empty(stack) ? null : Objects.requireNonNull(stack).clone());
        }
        push();
    }

    synchronized void clear() {
        pull(Reach.EVERY, 0);
        for (int i = 0; i < slots.length; i++) {
            put(i, null);
        }
        push();
    }

    synchronized boolean isEmpty() {
        pull(Reach.EMPTY, 0);
        for (ItemStack stack : counting()) {
            if (!empty(stack)) {
                return false;
            }
        }
        return true;
    }

    synchronized int firstEmpty(int to) {
        pull(Reach.CONTENTS, 0);
        return free(to);
    }

    synchronized int first(Material material) {
        pull(Reach.CONTENTS, 0);
        for (int i = 0; i < counted; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && Objects.requireNonNull(stack).getType() == material) {
                return i;
            }
        }
        return -1;
    }

    synchronized int first(ItemStack item, boolean withAmount) {
        pull(Reach.CONTENTS, 0);
        for (int i = 0; i < counted; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && (withAmount ? item.equals(stack) : item.isSimilar(stack))) {
                return i;
            }
        }
        return -1;
    }

    synchronized boolean contains(Material material, int amount) {
        pull(Reach.CONTENTS, 0);
        int found = 0;
        for (ItemStack stack : counting()) {
            if (!empty(stack) && Objects.requireNonNull(stack).getType() == material) {
                found += stack.getAmount();
            }
        }
        return found >= amount;
    }

    synchronized boolean containsSimilar(ItemStack item, int amount) {
        pull(Reach.CONTENTS, 0);
        int found = 0;
        for (ItemStack stack : counting()) {
            if (!empty(stack) && item.isSimilar(stack)) {
                found += Objects.requireNonNull(stack).getAmount();
            }
        }
        return found >= amount;
    }

    synchronized int countEqual(ItemStack item) {
        pull(Reach.CONTENTS, 0);
        int found = 0;
        for (ItemStack stack : counting()) {
            if (!empty(stack) && item.equals(stack)) {
                found++;
            }
        }
        return found;
    }

    synchronized HashMap<Integer, ItemStack> all(Material material) {
        pull(Reach.CONTENTS, 0);
        HashMap<Integer, ItemStack> out = new HashMap<>();
        for (int i = 0; i < counted; i++) {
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
        pull(Reach.CONTENTS, 0);
        for (int i = 0; i < counted; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && item.equals(stack)) {
                out.put(i, Objects.requireNonNull(stack));
            }
        }
        return out;
    }

    synchronized void remove(Material material) {
        pull(Reach.CONTENTS, 0);
        drop(stack -> stack.getType() == material);
    }

    synchronized void remove(ItemStack item) {
        pull(Reach.CONTENTS, 0);
        drop(item::equals);
    }

    // Empties the stacks that match as stored.
    private void drop(Predicate<ItemStack> test) {
        int[] hits = IntStream.range(0, counted)
                .filter(i -> !empty(slots[i]) && test.test(Objects.requireNonNull(slots[i]))).toArray();
        boolean sealed = lootable();
        for (int i : hits) {
            if (sealed) {
                pull(Reach.SLOT, i);
                sealed = false;
            }
            put(i, null);
        }
        push();
    }

    private boolean lootable() {
        Mirror m = mirror;
        return m != null && m.lootable();
    }

    // First slot with a similar stack of less than a limit.
    private int similar(ItemStack item, int to, int limit) {
        for (int i = 0; i < to; i++) {
            ItemStack stack = slots[i];
            if (!empty(stack) && item.isSimilar(stack) && Objects.requireNonNull(stack).getAmount() < limit) {
                return i;
            }
        }
        return -1;
    }

    private int free(int to) {
        for (int i = 0; i < to; i++) {
            if (empty(slots[i])) {
                return i;
            }
        }
        return -1;
    }

    // Merges into similar stacks first.
    synchronized HashMap<Integer, ItemStack> add(int to, ItemStack... items) {
        pull(Reach.CONTENTS, 0);
        boolean sealed = lootable();
        HashMap<Integer, ItemStack> leftover = new HashMap<>();
        for (int index = 0; index < items.length; index++) {
            ItemStack item = Objects.requireNonNull(items[index], "Item cannot be null");
            int remaining = item.getAmount();
            int limit = Math.min(maxStack, item.getMaxStackSize());
            while (remaining > 0) {
                int partial = similar(item, to, limit);
                int slot = partial >= 0 ? partial : free(to);
                if (slot < 0 || limit <= 0) {
                    break;
                }
                if (sealed) {
                    // The first change rolls the loot.
                    pull(Reach.SLOT, slot);
                    sealed = false;
                }
                ItemStack stack = slots[slot];
                int have = partial >= 0 && !empty(stack) ? Objects.requireNonNull(stack).getAmount() : 0;
                int moved = Math.min(limit - have, remaining);
                if (have > 0) {
                    Objects.requireNonNull(stack).setAmount(have + moved);
                    touched[slot] = true;
                } else {
                    ItemStack placed = item.clone();
                    placed.setAmount(moved);
                    put(slot, placed);
                }
                remaining -= moved;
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
        pull(Reach.CONTENTS, 0);
        boolean sealed = lootable();
        HashMap<Integer, ItemStack> leftover = new HashMap<>();
        for (int index = 0; index < items.length; index++) {
            ItemStack item = Objects.requireNonNull(items[index], "Item cannot be null");
            int remaining = item.getAmount();
            while (remaining > 0) {
                int slot = similar(item, counted, Integer.MAX_VALUE);
                if (slot < 0) {
                    break;
                }
                if (sealed) {
                    pull(Reach.SLOT, slot);
                    sealed = false;
                }
                ItemStack stack = slots[slot];
                int have = empty(stack) ? 0 : Objects.requireNonNull(stack).getAmount();
                int taken = Math.min(have, remaining);
                remaining -= taken;
                if (taken == have) {
                    put(slot, null);
                } else {
                    Objects.requireNonNull(stack).setAmount(have - taken);
                    touched[slot] = true;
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
        return new Slots(this, start);
    }

    /** Walks the slots live. */
    private static final class Slots implements ListIterator<ItemStack> {

        private final SlotStore store;
        private int next;
        private int last = -1;

        Slots(SlotStore store, int start) {
            this.store = store;
            this.next = start;
        }

        @Override
        public boolean hasNext() {
            return next < store.size();
        }

        @Override
        public ItemStack next() {
            if (!hasNext()) {
                throw new NoSuchElementException();
            }
            last = next++;
            return store.get(last);
        }

        @Override
        public int nextIndex() {
            return next;
        }

        @Override
        public boolean hasPrevious() {
            return next > 0;
        }

        @Override
        public ItemStack previous() {
            if (!hasPrevious()) {
                throw new NoSuchElementException();
            }
            last = --next;
            return store.get(last);
        }

        @Override
        public int previousIndex() {
            return next - 1;
        }

        @Override
        public void set(ItemStack item) {
            if (last < 0) {
                throw new IllegalStateException("No slot was read yet");
            }
            store.set(last, item);
        }

        @Override
        public void add(ItemStack item) {
            throw new UnsupportedOperationException("An inventory cannot change its size");
        }

        @Override
        public void remove() {
            throw new UnsupportedOperationException("An inventory cannot change its size");
        }
    }
}
