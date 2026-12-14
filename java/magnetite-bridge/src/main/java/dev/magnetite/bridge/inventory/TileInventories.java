package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Supplier;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.BrewerInventory;
import org.bukkit.inventory.ChiseledBookshelfInventory;
import org.bukkit.inventory.DecoratedPotInventory;
import org.bukkit.inventory.FurnaceInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.JukeboxInventory;
import org.bukkit.inventory.LecternInventory;
import org.bukkit.inventory.ShelfInventory;
import org.jspecify.annotations.Nullable;

/** Items and inventories of block states, live in the world or in the saved data of the state. */
public final class TileInventories {

    private static final String ITEMS = "Items";
    private static final String SLOT = "Slot";

    private TileInventories() {
    }

    /** Returns the stack of a saved item, null for none. */
    public static @Nullable ItemStack item(@Nullable Object tag) {
        return tag == null ? null : ComponentStore.fromNbt(List.of(tag)).getFirst();
    }

    /** Returns the saved form of a stack, null for an empty one. */
    public static @Nullable Object tag(@Nullable ItemStack stack) {
        return stack == null || stack.isEmpty() ? null : ComponentStore.toNbt(List.of(stack)).getFirst();
    }

    /** Returns the stack in a slot of a saved item list, null for none. */
    public static @Nullable ItemStack savedItem(Map<String, Object> data, int slot) {
        return item(entry(data, slot));
    }

    /** Puts a stack into a slot of a saved item list. */
    public static void savedItem(Map<String, Object> data, int slot, @Nullable ItemStack stack) {
        List<Object> items = new ArrayList<>();
        if (data.get(ITEMS) instanceof List<?> saved) {
            saved.stream().filter(o -> !holds(o, slot)).forEach(items::add);
        }
        if (tag(stack) instanceof Map<?, ?> item) {
            Map<String, Object> entry = Nbt.compound();
            entry.put(SLOT, (byte) slot);
            item.forEach((k, v) -> entry.put((String) k, v));
            items.add(entry);
        }
        data.put(ITEMS, items);
    }

    private static boolean holds(Object entry, int slot) {
        return entry instanceof Map<?, ?> m && m.get(SLOT) instanceof Number n && (n.intValue() & 255) == slot;
    }

    private static @Nullable Object entry(Map<String, Object> data, int slot) {
        if (data.get(ITEMS) instanceof List<?> saved) {
            for (Object o : saved) {
                if (holds(o, slot)) {
                    return o;
                }
            }
        }
        return null;
    }

    /** Opens the live inventory of a placed container, null when the block is none. */
    public static @Nullable Inventory live(int world, int x, int y, int z, @Nullable InventoryHolder holder) {
        Inventory plain = BlockInventories.of(world, x, y, z, holder);
        return plain == null ? null : typed(plain, holder);
    }

    /** Opens the live inventory of one half of a chest. */
    public static Inventory half(int world, int x, int y, int z, boolean left, @Nullable InventoryHolder holder) {
        return BlockInventories.half(world, x, y, z, left, holder);
    }

    /** Creates an empty inventory of a container type that is not linked to a block, null for other types. */
    public static @Nullable Inventory menu(String kind, @Nullable InventoryHolder holder) {
        InventoryType type = BlockInventories.typeOf(kind);
        return type == null ? null : typed(new MagnetiteInventory(holder, type, sizeOf(type)), holder);
    }

    // The crafter type counts the result slot, which the block does not save.
    private static int sizeOf(InventoryType type) {
        return type == InventoryType.CRAFTER ? 9 : type.getDefaultSize();
    }

    /** Opens an inventory over the saved data of a container, null for a type without one. */
    public static @Nullable Inventory saved(String kind, Supplier<Map<String, Object>> data, Runnable changed,
            @Nullable InventoryHolder holder) {
        InventoryType type = BlockInventories.typeOf(kind);
        if (type == null) {
            return null;
        }
        String single = switch (type) {
            case JUKEBOX -> "RecordItem";
            case LECTERN -> "Book";
            case DECORATED_POT -> "item";
            default -> null;
        };
        int size = sizeOf(type);
        SlotStore store = new SlotStore(size, new Saved(data, changed, single, size));
        return typed(new MagnetiteInventory(holder, type, store), holder);
    }

    /** Narrows an inventory to the interface of its type, such as FurnaceInventory. */
    public static Inventory typed(Inventory plain, @Nullable InventoryHolder holder) {
        Class<? extends Inventory> type = switch (plain.getType()) {
            case FURNACE, BLAST_FURNACE, SMOKER -> FurnaceInventory.class;
            case BREWING -> BrewerInventory.class;
            case CHISELED_BOOKSHELF -> ChiseledBookshelfInventory.class;
            case DECORATED_POT -> DecoratedPotInventory.class;
            case JUKEBOX -> JukeboxInventory.class;
            case LECTERN -> LecternInventory.class;
            case SHELF -> ShelfInventory.class;
            default -> Inventory.class;
        };
        return TypedInventories.narrow(plain, type, holder, new TypedInventories.Ref());
    }

    /** Reads and writes the items in saved block entity data, a list of slots or one item under its own key. */
    private static final class Saved implements SlotStore.Mirror {

        private final Supplier<Map<String, Object>> data;
        private final Runnable changed;
        private final @Nullable String single;
        private final int size;
        // What the slots were last made from, so the same data is not turned into items twice.
        private byte[] seen = new byte[0];
        private byte[][] slots = new byte[0][];

        Saved(Supplier<Map<String, Object>> data, Runnable changed, @Nullable String single, int size) {
            this.data = data;
            this.changed = changed;
            this.single = single;
            this.size = size;
        }

        private static List<Object> tags(Map<String, Object> data, @Nullable String single, int size) {
            List<Object> out = new ArrayList<>();
            for (int i = 0; i < size; i++) {
                Object tag = single != null ? data.get(single) : entry(data, i);
                out.add(Objects.requireNonNullElseGet(tag, Nbt::compound));
            }
            return out;
        }

        @Override
        public byte[][] read() {
            List<Object> tags = tags(data.get(), single, size);
            byte[] now = Nbt.encode(tags);
            if (!Arrays.equals(now, seen)) {
                List<@Nullable Object> set = new ArrayList<>(tags);
                set.replaceAll(t -> t instanceof Map<?, ?> m && m.isEmpty() ? null : t);
                slots = ComponentStore.fromNbt(set).stream().map(ItemCodec::encode).toArray(byte[][]::new);
                seen = now;
            }
            return slots.clone();
        }

        @Override
        public void write(int slot, byte[] item) {
            ItemStack stack = ItemCodec.decode(item);
            if (single == null) {
                savedItem(data.get(), slot, stack);
            } else {
                Object tag = tag(stack);
                if (tag == null) {
                    data.get().remove(single);
                } else {
                    data.get().put(single, tag);
                }
            }
            changed.run();
        }
    }
}
