package dev.magnetite.bridge.plugin;

import net.kyori.adventure.key.Key;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.jspecify.annotations.Nullable;

/** Translates the sounds of item components for plugins built when those were keys. */
public final class OldSounds {

    private OldSounds() {
    }

    /** Returns the sound of a key, also one that only a resource pack knows. */
    public static @Nullable Sound sound(@Nullable Key key) {
        if (key == null) {
            return null;
        }
        Sound known = Registry.SOUND_EVENT.get(key);
        return known != null ? known : Sound.create(key, null);
    }

    /** Returns the key of a sound. */
    public static @Nullable Key key(@Nullable Sound sound) {
        return sound == null ? null : sound.location();
    }
}
