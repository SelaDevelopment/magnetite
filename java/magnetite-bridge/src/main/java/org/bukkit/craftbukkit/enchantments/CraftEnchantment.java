// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.enchantments;

import dev.magnetite.bridge.vanilla.Holders;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import org.bukkit.enchantments.Enchantment;

/** Enchantment conversions under their CraftBukkit name. */
public final class CraftEnchantment {

    private CraftEnchantment() {
    }

    /** Returns the Bukkit value of a registry holder. */
    public static Enchantment minecraftHolderToBukkit(Holder<net.minecraft.world.item.enchantment.Enchantment> minecraft) {
        return Holders.bukkit(minecraft, Enchantment.class);
    }

    /** Returns the registry holder of a Bukkit value. */
    public static Holder<net.minecraft.world.item.enchantment.Enchantment> bukkitToMinecraftHolder(Enchantment bukkit) {
        return Holders.minecraft(bukkit, Registries.ENCHANTMENT);
    }
}
