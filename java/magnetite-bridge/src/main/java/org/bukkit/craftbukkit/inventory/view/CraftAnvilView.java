// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory.view;

import dev.magnetite.bridge.inventory.MenuViews;
import net.kyori.adventure.text.Component;
import org.bukkit.entity.HumanEntity;
import org.bukkit.inventory.Inventory;

/** The view of an anvil menu. */
public final class CraftAnvilView extends MenuViews.Anvil {

    /** Creates the view. */
    public CraftAnvilView(HumanEntity player, Inventory top, Component title, MenuViews.Plan plan) {
        super(player, top, title, plan);
    }
}
