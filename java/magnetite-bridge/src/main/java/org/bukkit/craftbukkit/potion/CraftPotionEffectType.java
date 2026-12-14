package org.bukkit.craftbukkit.potion;

import dev.magnetite.bridge.vanilla.Keys;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.effect.MobEffect;
import org.bukkit.Registry;
import org.bukkit.potion.PotionEffectType;

/** Potion effect conversions under their CraftBukkit name. */
public final class CraftPotionEffectType {

    private CraftPotionEffectType() {
    }

    /** Returns the Bukkit type of a Minecraft effect. */
    public static PotionEffectType minecraftToBukkit(MobEffect minecraft) {
        return Registry.MOB_EFFECT.getOrThrow(Keys.of(BuiltInRegistries.MOB_EFFECT, minecraft));
    }

    /** Returns the Minecraft effect of a Bukkit type. */
    public static MobEffect bukkitToMinecraft(PotionEffectType bukkit) {
        return Keys.find(BuiltInRegistries.MOB_EFFECT, Registry.MOB_EFFECT.getKeyOrThrow(bukkit));
    }

    /** Returns the registry holder of an effect, which packets take. */
    public static Holder<MobEffect> bukkitToMinecraftHolder(PotionEffectType bukkit) {
        return BuiltInRegistries.MOB_EFFECT.wrapAsHolder(bukkitToMinecraft(bukkit));
    }
}
