// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.entity;

import dev.magnetite.bridge.vanilla.Keys;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** Entity type conversions under their CraftBukkit name. */
public final class CraftEntityType {

    private CraftEntityType() {
    }

    /** Returns the Bukkit type of a Minecraft one. */
    public static EntityType minecraftToBukkit(net.minecraft.world.entity.EntityType<?> minecraft) {
        return Registry.ENTITY_TYPE.getOrThrow(Keys.of(BuiltInRegistries.ENTITY_TYPE, minecraft));
    }

    /** Returns the Minecraft type of a Bukkit one. */
    public static net.minecraft.world.entity.EntityType<?> bukkitToMinecraft(EntityType bukkit) {
        return Keys.find(BuiltInRegistries.ENTITY_TYPE, bukkit.getKey());
    }

    /** Returns the registry holder of a type. */
    public static Holder<net.minecraft.world.entity.EntityType<?>> bukkitToMinecraftHolder(EntityType bukkit) {
        return BuiltInRegistries.ENTITY_TYPE.wrapAsHolder(bukkitToMinecraft(bukkit));
    }

    /** Returns the key of a type as text. */
    public static String bukkitToString(EntityType bukkit) {
        return bukkit.getKey().toString();
    }

    /** Returns the type of a key in text. */
    public static @Nullable EntityType stringToBukkit(String key) {
        NamespacedKey id = NamespacedKey.fromString(key);
        return id == null ? null : Registry.ENTITY_TYPE.get(id);
    }
}
