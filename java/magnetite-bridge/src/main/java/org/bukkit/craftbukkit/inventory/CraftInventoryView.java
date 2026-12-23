// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.game.ClientboundOpenScreenPacket;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.world.inventory.AbstractContainerMenu;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.craftbukkit.util.CraftChatMessage;
import org.bukkit.inventory.InventoryView;

/** Changes the title of an open window. */
public final class CraftInventoryView {

    private CraftInventoryView() {
    }

    /** Shows a new title on the window a player looks at. */
    public static void sendInventoryTitleChange(InventoryView view, String title) {
        if (!(view.getPlayer() instanceof CraftPlayer player) || !view.getTopInventory().getType().isCreatable()) {
            throw new IllegalArgumentException("Only the title of a window a player can open may change");
        }
        ServerPlayer handle = player.getHandle();
        AbstractContainerMenu menu = handle.containerMenu;
        Component text = CraftChatMessage.fromStringOrEmpty(title);
        handle.connection.send(new ClientboundOpenScreenPacket(menu.containerId, menu.getType(), text));
        player.updateInventory();
    }
}
