// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit;

import dev.magnetite.bridge.vanilla.Holders;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.entity.decoration.painting.PaintingVariant;
import org.bukkit.Art;

/** Painting conversions under their CraftBukkit name. */
public final class CraftArt {

    private CraftArt() {
    }

    /** Returns the Bukkit value of a registry holder. */
    public static Art minecraftHolderToBukkit(Holder<PaintingVariant> minecraft) {
        return Holders.bukkit(minecraft, Art.class);
    }

    /** Returns the registry holder of a Bukkit value. */
    public static Holder<PaintingVariant> bukkitToMinecraftHolder(Art bukkit) {
        return Holders.minecraft(bukkit, Registries.PAINTING_VARIANT);
    }
}
