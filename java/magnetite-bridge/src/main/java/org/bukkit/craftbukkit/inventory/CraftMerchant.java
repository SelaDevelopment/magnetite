// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.inventory;

import org.bukkit.inventory.Merchant;

/** A merchant with a Minecraft side. */
public interface CraftMerchant extends Merchant {

    /** Returns the Minecraft merchant. */
    net.minecraft.world.item.trading.Merchant getMerchant();
}
