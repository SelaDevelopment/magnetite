package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.util.Arrays;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.event.inventory.InventoryType;
import org.jspecify.annotations.Nullable;

/** Link between a plugin made inventory and the clients that view it. */
public final class PluginMenu implements SlotStore.Mirror {

    /** Menu op, opens the record. */
    public static final int OP_OPEN = 0;
    /** Menu op, closes the open menu. */
    public static final int OP_CLOSE = 1;
    /** Menu op, sets one slot. */
    public static final int OP_SET = 2;

    /** Menu code of the jukebox menu, a chest of three rows with a playlist slot. */
    public static final int JUKEBOX_CODE = 125;

    private final byte[][] received;
    private final Set<Integer> viewers = ConcurrentHashMap.newKeySet();

    PluginMenu(int size) {
        received = new byte[size][];
        Arrays.fill(received, new byte[0]);
    }

    /** Returns the menu code Rust uses for a plugin menu type. */
    public static int code(InventoryType type, int size) {
        return switch (type) {
            case CHEST, ENDER_CHEST, BARREL -> Math.max(1, Math.min(6, size / 9));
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

    /** Records a viewer and sends the menu to it. */
    void open(int player, int code, String titleJson, byte[][] contents) {
        viewers.add(player);
        for (int i = 0; i < contents.length && i < received.length; i++) {
            received[i] = contents[i];
        }
        Wire.Writer w = new Wire.Writer().i32(code).text(titleJson).i32(contents.length);
        for (byte[] item : contents) {
            w.bytes(item);
        }
        Native.playerMenu(player, OP_OPEN, w.toBytes());
    }

    /** Forgets a viewer. */
    public void closed(int player) {
        viewers.remove(player);
    }

    /** Asks Rust to close the menu of a viewer. */
    void close(int player) {
        Native.playerMenu(player, OP_CLOSE, new byte[0]);
    }

    /** Takes the contents Rust reported. */
    public void receive(byte[][] items) {
        for (int i = 0; i < items.length && i < received.length; i++) {
            received[i] = items[i];
        }
    }

    /** Returns the live set of host ids of the players viewing the menu. */
    public Set<Integer> viewers() {
        return viewers;
    }

    @Override
    public byte @Nullable [][] read() {
        return received.clone();
    }

    @Override
    public void write(int slot, byte[] item) {
        received[slot] = item;
        if (viewers.isEmpty()) {
            return;
        }
        byte[] record = new Wire.Writer().i32(slot).bytes(item).toBytes();
        for (int viewer : viewers) {
            Native.playerMenu(viewer, OP_SET, record);
        }
    }
}
