package org.bukkit.craftbukkit;

import dev.magnetite.bridge.vanilla.Keys;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.sounds.SoundEvent;
import org.bukkit.Registry;
import org.bukkit.Sound;

/** Sound conversions under their CraftBukkit name. */
public final class CraftSound {

    private CraftSound() {
    }

    /** Returns the Bukkit sound of a Minecraft one. */
    public static Sound minecraftToBukkit(SoundEvent minecraft) {
        return Registry.SOUND_EVENT.getOrThrow(Keys.of(BuiltInRegistries.SOUND_EVENT, minecraft));
    }

    /** Returns the Minecraft sound of a Bukkit one. */
    public static SoundEvent bukkitToMinecraft(Sound bukkit) {
        return Keys.find(BuiltInRegistries.SOUND_EVENT, Registry.SOUND_EVENT.getKeyOrThrow(bukkit));
    }

    /** Returns the registry holder of a sound, which packets take. */
    public static Holder<SoundEvent> bukkitToMinecraftHolder(Sound bukkit) {
        return BuiltInRegistries.SOUND_EVENT.wrapAsHolder(bukkitToMinecraft(bukkit));
    }
}
