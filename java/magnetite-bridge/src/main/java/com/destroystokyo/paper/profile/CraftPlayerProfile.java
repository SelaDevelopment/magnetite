package com.destroystokyo.paper.profile;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import java.util.UUID;
import org.bukkit.configuration.serialization.SerializableAs;
import org.jspecify.annotations.Nullable;

/** The profile class Paper hands out, with its authlib handle. */
@SerializableAs("PlayerProfile")
public class CraftPlayerProfile extends MagnetitePlayerProfile {

    /** Creates a profile. */
    public CraftPlayerProfile(@Nullable UUID id, @Nullable String name) {
        super(id, name);
    }

    /** Creates a profile with the id, name and properties of a game profile. */
    public CraftPlayerProfile(GameProfile profile) {
        super(AuthlibProfiles.id(profile), AuthlibProfiles.name(profile), AuthlibProfiles.properties(profile));
    }

    /** Returns the authlib game profile of this profile. */
    public GameProfile getGameProfile() {
        return AuthlibProfiles.toGameProfile(this);
    }

    /** Returns the authlib game profile of a profile. */
    public static GameProfile asAuthlib(PlayerProfile profile) {
        return AuthlibProfiles.toGameProfile(profile);
    }

    /** Returns a copy of a profile as an authlib game profile. */
    public static GameProfile asAuthlibCopy(PlayerProfile profile) {
        return AuthlibProfiles.toGameProfile(profile);
    }

    /** Returns a Paper profile copied from a game profile. */
    public static PlayerProfile asBukkitCopy(GameProfile profile) {
        return new CraftPlayerProfile(profile);
    }

    /** Returns a Paper profile of a game profile. Game profiles cannot change, so it is a copy. */
    public static PlayerProfile asBukkitMirror(GameProfile profile) {
        return new CraftPlayerProfile(profile);
    }
}
