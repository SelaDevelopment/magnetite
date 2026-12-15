// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.event;

import dev.magnetite.bridge.vanilla.LivePlayer;
import net.minecraft.world.entity.player.Player;
import org.bukkit.event.inventory.InventoryCloseEvent;

/** Fires events for plugins that work with Minecraft's own classes. */
public final class CraftEventFactory {

    private CraftEventFactory() {
    }

    /** Closes the menu of a player for plugins and leaves the client to the caller. */
    public static void handleInventoryCloseEvent(Player human) {
        handleInventoryCloseEvent(human, InventoryCloseEvent.Reason.UNKNOWN);
    }

    /** Closes the menu of a player for plugins and leaves the client to the caller. */
    public static void handleInventoryCloseEvent(Player human, InventoryCloseEvent.Reason reason) {
        if (human instanceof LivePlayer player) {
            player.endMenu(reason);
        }
    }
}
