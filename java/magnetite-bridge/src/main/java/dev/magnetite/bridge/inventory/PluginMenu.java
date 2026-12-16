package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.lang.ref.Cleaner;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Bukkit;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** The slots every window of one inventory shows. */
public final class PluginMenu implements SlotStore.Mirror {

    /** Opens the record. */
    public static final int OP_OPEN = 0;
    /** Closes the open menu. */
    public static final int OP_CLOSE = 1;

    /** Menu code of the jukebox menu. */
    public static final int JUKEBOX_CODE = 125;

    private static final int MAX_ROWS = 6;
    private static final int ROW = 9;

    private static final int SHARED = 21;
    private static final int SHARE = 0;
    private static final int READ = 1;
    private static final int WRITE = 2;
    private static final int FORGET = 3;

    private static final Cleaner CLEANER = Cleaner.create();
    // Menus in front of inventories that are kept elsewhere.
    private static final Set<PluginMenu> LINKED = ConcurrentHashMap.newKeySet();

    private final byte[][] slots;
    private final Set<Integer> viewers = ConcurrentHashMap.newKeySet();
    // The inventory behind a linked menu with the slots both sides last agreed on.
    private final @Nullable SlotStore behind;
    private final byte[][] agreed;
    private volatile int lastViewer = -1;
    // The number Rust knows the slots by once somebody looked at them.
    private long key;
    private long version;

    PluginMenu(int size) {
        this.slots = new byte[size][];
        Arrays.fill(slots, new byte[0]);
        this.behind = null;
        this.agreed = new byte[0][];
    }

    /** Creates a menu that shows the first slots of an inventory kept elsewhere. */
    PluginMenu(SlotStore behind, int size) {
        this.behind = behind;
        byte[][] real = behind.encoded();
        this.slots = new byte[size][];
        Arrays.fill(slots, new byte[0]);
        for (int i = 0; real != null && i < size && i < real.length; i++) {
            slots[i] = real[i];
        }
        this.agreed = slots.clone();
        LINKED.add(this);
    }

    /** Returns the menu code Rust uses for a plugin menu type. */
    public static int code(InventoryType type, int size) {
        return switch (type) {
            case CHEST, ENDER_CHEST, BARREL -> Math.max(1, Math.min(MAX_ROWS, size / ROW));
            case DISPENSER, DROPPER -> 100;
            case HOPPER -> 101;
            case SHULKER_BOX -> 102;
            case FURNACE -> 110;
            case BLAST_FURNACE -> 111;
            case SMOKER -> 112;
            case WORKBENCH -> 113;
            case ANVIL -> 114;
            case ENCHANTING -> 115;
            case BREWING -> 116;
            case BEACON -> 117;
            case GRINDSTONE -> 118;
            case LOOM -> 119;
            case CARTOGRAPHY -> 120;
            case SMITHING -> 121;
            case STONECUTTER -> 122;
            case LECTERN -> 123;
            case CRAFTER -> 124;
            case JUKEBOX -> JUKEBOX_CODE;
            default -> throw new IllegalArgumentException("Inventories of type " + type + " cannot be opened");
        };
    }

    /** Returns the menu code of the window any inventory opens in. */
    public static int windowCode(InventoryType type, int size) {
        return switch (type) {
            case PLAYER -> 4;
            case CHEST, ENDER_CHEST, BARREL -> {
                if (size <= 0 || size % ROW != 0 || size > MAX_ROWS * ROW) {
                    throw new IllegalArgumentException("Unsupported custom inventory size " + size);
                }
                yield size / ROW;
            }
            case CRAFTING, CREATIVE, MERCHANT, COMPOSTER, CHISELED_BOOKSHELF, SHELF, DECORATED_POT -> 3;
            default -> code(type, size);
        };
    }

    /** Returns how many slots of an inventory the window of a code shows. */
    static int shownSlots(int code, int size) {
        return Math.min(code <= MAX_ROWS ? code * ROW : MenuViews.sizeOf(code), size);
    }

    /** Records a viewer and sends the menu to it. */
    void open(int player, int code, String titleJson) {
        Wire.Writer w = new Wire.Writer();
        synchronized (this) {
            if (key == 0) {
                share();
            }
            boolean shared = key != 0;
            w.i64(key).i32(code).text(titleJson).i32(shared ? 0 : slots.length);
            for (int i = 0; !shared && i < slots.length; i++) {
                w.bytes(slots[i]);
            }
        }
        viewers.add(player);
        lastViewer = player;
        Native.playerMenu(player, OP_OPEN, w.toBytes());
    }

    // Hands the slots to Rust where every window works on them.
    private void share() {
        Wire.Writer w = new Wire.Writer().i32(SHARED).i32(SHARE).i32(slots.length);
        for (byte[] slot : slots) {
            w.bytes(slot);
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, w.toBytes());
        if (r.ok()) {
            key = r.reader().i64();
            version = 1;
            CLEANER.register(this, new Forget(key));
        }
    }

    /** Lets Rust forget slots nobody can reach any more. */
    private record Forget(long key) implements Runnable {

        @Override
        public void run() {
            HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(SHARED).i32(FORGET).i64(key).toBytes());
        }
    }

    /** Forgets a viewer. */
    public void closed(int player) {
        viewers.remove(player);
    }

    /** Asks Rust to close the menu of a viewer. */
    void close(int player) {
        Native.playerMenu(player, OP_CLOSE, new byte[0]);
    }

    /** Returns the live set of host ids of the players viewing the menu. */
    public Set<Integer> viewers() {
        return viewers;
    }

    /** Returns the online players viewing the menu. */
    List<HumanEntity> people() {
        List<HumanEntity> out = new ArrayList<>();
        if (!viewers.isEmpty()) {
            for (Player p : Bukkit.getOnlinePlayers()) {
                if (viewers.contains(p.getEntityId())) {
                    out.add(p);
                }
            }
        }
        return out;
    }

    @Override
    public synchronized byte @Nullable [][] read() {
        if (key != 0) {
            HostCall.Result r = HostCall.ask(HostCall.SERVER, 0,
                    new Wire.Writer().i32(SHARED).i32(READ).i64(key).i64(version).toBytes());
            if (r.ok()) {
                Wire.Reader in = r.reader();
                version = in.i64();
                int count = in.i32();
                for (int i = 0; i < count; i++) {
                    byte[] now = in.bytes();
                    if (i < slots.length && !Arrays.equals(now, slots[i])) {
                        slots[i] = now;
                    }
                }
            }
        }
        return slots.clone();
    }

    @Override
    public synchronized void write(int slot, byte[] item) {
        slots[slot] = item;
        if (key == 0) {
            return;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(SHARED).i32(WRITE).i64(key).i32(slot).bytes(item).toBytes());
        // Other changes since the last read still have to come in.
        if (r.ok() && r.reader().i64() == version + 1) {
            version++;
        }
    }

    // Linked menus

    /** Carries changes between the windows and the inventories behind them. */
    public static void tick() {
        for (PluginMenu menu : LINKED) {
            menu.sync();
            if (menu.viewers.isEmpty()) {
                LINKED.remove(menu);
            }
        }
    }

    /** Closes the windows in front of the slots of a leaving player. */
    public static void leave(MenuTop... tops) {
        for (MenuTop top : tops) {
            PluginMenu menu = top.menu();
            if (menu != null && LINKED.contains(menu)) {
                menu.sync();
                menu.shut();
            }
        }
    }

    /** Tells whether this menu still shows the inventory behind it. */
    boolean live() {
        return behind == null || LINKED.contains(this);
    }

    /** Carries changes between the window and the inventory behind it. */
    public synchronized void sync() {
        SlotStore store = behind;
        if (store == null) {
            return;
        }
        byte[][] real = store.encoded();
        if (real == null) {
            shut();
            return;
        }
        byte[][] shown = read();
        if (shown == null) {
            return;
        }
        for (int i = 0; i < agreed.length && i < real.length; i++) {
            byte[] before = agreed[i];
            boolean moved = !Arrays.equals(shown[i], before);
            if (!Arrays.equals(real[i], before)) {
                agreed[i] = real[i];
                write(i, real[i]);
                if (moved) {
                    undo(before, shown[i]);
                }
            } else if (moved) {
                agreed[i] = shown[i];
                store.take(i, shown[i]);
            }
        }
    }

    // Takes a change of a viewer back when the slot changed behind the window too.
    private void undo(byte[] before, byte[] shown) {
        Player viewer = null;
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (p.getEntityId() == lastViewer) {
                viewer = p;
            }
        }
        if (viewer == null) {
            return;
        }
        ItemStack had = ItemCodec.decode(before);
        ItemStack has = ItemCodec.decode(shown);
        boolean same = had != null && has != null && had.isSimilar(has);
        if (had != null) {
            int taken = had.getAmount() - (same ? has.getAmount() : 0);
            ItemStack cursor = viewer.getItemOnCursor();
            if (taken > 0 && cursor.isSimilar(had)) {
                int held = Math.min(taken, cursor.getAmount());
                viewer.setItemOnCursor(cursor.getAmount() == held ? null : cursor.asQuantity(cursor.getAmount() - held));
                taken -= held;
            }
            if (taken > 0) {
                viewer.getInventory().removeItem(had.asQuantity(taken));
            }
        }
        if (has != null) {
            int put = has.getAmount() - (same ? had.getAmount() : 0);
            if (put > 0) {
                viewer.give(has.asQuantity(put));
            }
        }
    }

    // Closes every window.
    private void shut() {
        for (HumanEntity viewer : people()) {
            viewer.closeInventory(InventoryCloseEvent.Reason.UNLOADED);
        }
    }
}
