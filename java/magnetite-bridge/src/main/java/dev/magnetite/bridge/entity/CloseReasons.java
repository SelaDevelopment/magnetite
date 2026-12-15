package dev.magnetite.bridge.entity;

import java.util.List;
import org.bukkit.event.inventory.InventoryCloseEvent;

/** The numbers Rust and Java use for why a menu closes. */
@SuppressWarnings("deprecation")
public final class CloseReasons {

    private static final List<InventoryCloseEvent.Reason> CODES = List.of(InventoryCloseEvent.Reason.PLUGIN,
            InventoryCloseEvent.Reason.PLAYER, InventoryCloseEvent.Reason.OPEN_NEW, InventoryCloseEvent.Reason.CANT_USE,
            InventoryCloseEvent.Reason.DEATH, InventoryCloseEvent.Reason.DISCONNECT, InventoryCloseEvent.Reason.TELEPORT,
            InventoryCloseEvent.Reason.UNLOADED);

    private CloseReasons() {
    }

    /** Returns the number of a reason, minus one for an unknown one. */
    public static int code(InventoryCloseEvent.Reason reason) {
        return CODES.indexOf(reason);
    }

    /** Returns the reason of a number. */
    public static InventoryCloseEvent.Reason of(int code) {
        return code >= 0 && code < CODES.size() ? CODES.get(code) : InventoryCloseEvent.Reason.UNKNOWN;
    }
}
