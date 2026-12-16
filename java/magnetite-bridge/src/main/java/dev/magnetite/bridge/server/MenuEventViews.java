package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import dev.magnetite.bridge.inventory.MenuTop;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.inventory.PluginMenu;
import java.lang.reflect.Proxy;
import net.kyori.adventure.text.Component;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MenuType;

/** Proxy views and inventories of the menu events. */
final class MenuEventViews {

    private MenuEventViews() {
    }

    /** Reads the items of a list of slots. */
    static byte[][] slots(Wire.Reader in) {
        int n = in.i32();
        byte[][] out = new byte[Math.max(n, 0)][];
        for (int i = 0; i < out.length; i++) {
            out[i] = in.bytes();
        }
        return out;
    }

    /** The view of the menu a player has open. */
    static InventoryView shown(MagnetitePlayer p, boolean plugin, int code, byte[][] own) {
        InventoryView open = p.shownView();
        Inventory openTop = MenuViews.base(open.getTopInventory());
        if (plugin && openTop instanceof MenuTop top && top.menu() != null) {
            top.menu().sync();
            return open;
        }
        // The typed view of the open menu.
        if (open instanceof MenuViews.Linked linked && linked.code() == code) {
            return linked;
        }
        if (code == 0) {
            return p.inventoryView();
        }
        if (MenuViews.menuNameOf(code) != null) {
            return MenuViews.world(p, code, Component.empty(), own, null);
        }
        // A menu Rust owns shows as a plain inventory with the contents it sent.
        InventoryType type = switch (code) {
            case 100 -> InventoryType.DISPENSER;
            case 101 -> InventoryType.HOPPER;
            case 102 -> InventoryType.SHULKER_BOX;
            case PluginMenu.JUKEBOX_CODE -> InventoryType.CHEST;
            default -> InventoryType.CHEST;
        };
        int size = own.length == 0 ? type.getDefaultSize() : own.length;
        MenuType menuType = code == PluginMenu.JUKEBOX_CODE ? MenuType.JUKEBOX : null;
        Inventory top = type == InventoryType.CHEST ? p.getServer().createInventory(null, Math.max(9, size - size % 9))
                : p.getServer().createInventory(null, type);
        for (int i = 0; i < own.length && i < top.getSize(); i++) {
            ItemStack stack = ItemCodec.decode(own[i]);
            if (stack != null) {
                top.setItem(i, stack);
            }
        }
        return new MagnetiteInventoryView(p, top, p.getInventory(), Component.empty(), menuType);
    }
}
