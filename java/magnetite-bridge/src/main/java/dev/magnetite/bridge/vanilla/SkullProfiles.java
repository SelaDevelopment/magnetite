package dev.magnetite.bridge.vanilla;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import net.minecraft.world.item.component.ResolvableProfile;
import org.jspecify.annotations.Nullable;

/** Converts the profile that plugins read and write in the field of a head. */
public final class SkullProfiles {

    private SkullProfiles() {
    }

    /** Returns the value of the field for a profile. */
    public static @Nullable Object field(@Nullable Object profile) {
        if (!(profile instanceof PlayerProfile known)) {
            return null;
        }
        GameProfile game = AuthlibProfiles.toGameProfile(known);
        return VanillaMode.ready() ? Wrapped.of(game) : game;
    }

    /** Returns the Bukkit profile of a value a plugin put in the field. */
    public static @Nullable Object bukkit(@Nullable Object value) {
        if (value == null) {
            return null;
        }
        return AuthlibProfiles.fromGameProfile(value instanceof GameProfile game ? game : Wrapped.game(value));
    }

    // Loads only with the Minecraft classes.
    private static final class Wrapped {

        static Object of(GameProfile game) {
            return ResolvableProfile.createResolved(game);
        }

        static GameProfile game(Object value) {
            return ((ResolvableProfile) value).partialProfile();
        }
    }
}
