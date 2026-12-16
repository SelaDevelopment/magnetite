package dev.magnetite.bridge.inventory;

import net.kyori.adventure.text.Component;
import org.bukkit.inventory.Inventory;
import org.jspecify.annotations.Nullable;

/** An inventory that players can look at through a plugin menu. */
public interface MenuTop extends Inventory {

    /** Returns the menu behind the windows that show this inventory. */
    @Nullable PluginMenu menu();

    /** Returns the title its window gets. */
    Component title();

    /** Shows this inventory to a player in the window of a menu code. */
    void openFor(int player, String titleJson, int code);
}
