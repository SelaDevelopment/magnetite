// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.attribute;

import dev.magnetite.bridge.vanilla.Holders;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.jspecify.annotations.Nullable;

/** Attribute conversions under their CraftBukkit name. */
public final class CraftAttribute {

    private CraftAttribute() {
    }

    /** Returns the Bukkit value of a registry holder. */
    public static Attribute minecraftHolderToBukkit(Holder<net.minecraft.world.entity.ai.attributes.Attribute> minecraft) {
        return Holders.bukkit(minecraft, Attribute.class);
    }

    /** Returns the registry holder of a Bukkit value. */
    public static Holder<net.minecraft.world.entity.ai.attributes.Attribute> bukkitToMinecraftHolder(Attribute bukkit) {
        return Holders.minecraft(bukkit, Registries.ATTRIBUTE);
    }

    /** Returns the key of a value as text. */
    public static String bukkitToString(Attribute bukkit) {
        return bukkit.getKey().toString();
    }

    /** Returns the value of a key in text. */
    public static @Nullable Attribute stringToBukkit(String key) {
        NamespacedKey id = NamespacedKey.fromString(key);
        return id == null ? null : Registry.ATTRIBUTE.get(id);
    }
}
