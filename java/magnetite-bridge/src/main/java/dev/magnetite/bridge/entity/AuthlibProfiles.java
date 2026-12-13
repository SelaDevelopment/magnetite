package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.CraftPlayerProfile;
import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import com.google.common.collect.ImmutableMultimap;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.properties.Property;
import com.mojang.authlib.properties.PropertyMap;
import java.lang.reflect.InvocationHandler;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import org.bukkit.block.BlockState;
import org.bukkit.craftbukkit.block.CraftSkull;
import org.bukkit.craftbukkit.inventory.CraftMetaSkull;
import org.bukkit.inventory.meta.ItemMeta;
import org.jspecify.annotations.Nullable;

/** Converts between Paper profiles and authlib game profiles. Loaded only with authlib. */
@SuppressWarnings({"deprecation", "removal"})
public final class AuthlibProfiles {

    /** The id authlib and vanilla use for a profile without one. */
    public static final UUID NIL = new UUID(0, 0);

    private AuthlibProfiles() {
    }

    /** Builds the game profile of a profile, with the nil id and empty name where it has none. */
    public static GameProfile toGameProfile(org.bukkit.profile.PlayerProfile profile) {
        UUID id = profile.getUniqueId();
        String name = profile.getName();
        ImmutableMultimap.Builder<String, Property> properties = ImmutableMultimap.builder();
        if (profile instanceof PlayerProfile paper) {
            for (ProfileProperty p : paper.getProperties()) {
                properties.put(p.getName(), new Property(p.getName(), p.getValue(), p.getSignature()));
            }
        }
        return new GameProfile(id == null ? NIL : id, name == null ? "" : name, new PropertyMap(properties.build()));
    }

    /** Returns the id of a game profile, null for the nil id. */
    public static @Nullable UUID id(GameProfile profile) {
        return NIL.equals(profile.id()) ? null : profile.id();
    }

    /** Returns the name of a game profile, null for an empty name. */
    public static @Nullable String name(GameProfile profile) {
        return profile.name().isEmpty() ? null : profile.name();
    }

    /** Returns the properties of a game profile as Paper profile properties. */
    public static List<ProfileProperty> properties(GameProfile profile) {
        List<ProfileProperty> out = new ArrayList<>();
        for (Property p : profile.properties().values()) {
            out.add(new ProfileProperty(p.name(), p.value(), p.signature()));
        }
        return out;
    }

    /** Makes a Paper profile of a game profile. */
    public static MagnetitePlayerProfile fromGameProfile(GameProfile profile) {
        return new CraftPlayerProfile(profile);
    }

    /** Makes an empty profile of the class Paper hands out, which may lack both id and name. */
    static MagnetitePlayerProfile create(@Nullable UUID id, @Nullable String name) {
        return new CraftPlayerProfile(new GameProfile(id == null ? NIL : id, name == null ? "" : name));
    }

    /** Makes the skull meta class whose profile field plugins reflect on. */
    public static ItemMeta skullMeta(InvocationHandler handler) {
        return new CraftMetaSkull(handler);
    }

    /** Makes the skull block state class whose profile field plugins reflect on. */
    public static BlockState skull(InvocationHandler handler) {
        return new CraftSkull(handler);
    }
}
