// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.block;

import dev.magnetite.bridge.vanilla.Holders;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import org.bukkit.block.Biome;

/** Biome conversions under their CraftBukkit name. */
public final class CraftBiome {

    private CraftBiome() {
    }

    /** Returns the Bukkit value of a registry holder. */
    public static Biome minecraftHolderToBukkit(Holder<net.minecraft.world.level.biome.Biome> minecraft) {
        return Holders.bukkit(minecraft, Biome.class);
    }

    /** Returns the registry holder of a Bukkit value. */
    public static Holder<net.minecraft.world.level.biome.Biome> bukkitToMinecraftHolder(Biome bukkit) {
        return Holders.minecraft(bukkit, Registries.BIOME);
    }
}
