// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit;

import dev.magnetite.bridge.registry.MagnetiteRegistryAccess;
import dev.magnetite.bridge.vanilla.Holders;
import dev.magnetite.bridge.vanilla.VanillaRuntime;
import net.minecraft.core.Holder;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.resources.ResourceKey;
import org.bukkit.Keyed;

/** Conversions between the registries of Bukkit and Minecraft under their CraftBukkit name. */
public final class CraftRegistry {

    private CraftRegistry() {
    }

    /** Returns the registries clients get. */
    public static RegistryAccess getMinecraftRegistry() {
        return VanillaRuntime.registries();
    }

    /** Returns a Minecraft registry. */
    public static <E> Registry<E> getMinecraftRegistry(ResourceKey<? extends Registry<E>> key) {
        return getMinecraftRegistry().lookupOrThrow(key);
    }

    /** Returns the Bukkit value of a Minecraft one. */
    public static <B extends Keyed, M> B minecraftToBukkit(M minecraft, ResourceKey<? extends Registry<M>> key) {
        return minecraftHolderToBukkit(getMinecraftRegistry(key).wrapAsHolder(minecraft), key);
    }

    /** Returns the Bukkit value of a registry holder. */
    public static <B extends Keyed, M> B minecraftHolderToBukkit(Holder.Reference<M> minecraft) {
        return Holders.bukkit(minecraft, minecraft.key().registryKey());
    }

    /** Returns the Bukkit value of a registry holder. */
    public static <B extends Keyed, M> B minecraftHolderToBukkit(Holder<M> minecraft,
            ResourceKey<? extends Registry<M>> key) {
        return Holders.bukkit(minecraft, key);
    }

    /** Returns the Minecraft value of a Bukkit one. */
    public static <B extends Keyed, M> M bukkitToMinecraft(B bukkit) {
        return CraftRegistry.<B, M>bukkitToMinecraftHolder(bukkit).value();
    }

    /** Returns the registry holder of a Bukkit value. */
    @SuppressWarnings("unchecked")
    public static <B extends Keyed, M> Holder<M> bukkitToMinecraftHolder(B bukkit) {
        return (Holder<M>) Holders.minecraft(bukkit, MagnetiteRegistryAccess.of(bukkit).key().value());
    }
}
