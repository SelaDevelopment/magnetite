package dev.magnetite.bridge.entity;

import java.util.logging.Logger;
import org.bukkit.profile.PlayerProfile;

/** Whether Mojang authlib is on the class path. */
@SuppressWarnings({"deprecation", "removal"})
public final class Authlib {

    // The profile class and a class only the genuine Mojang jar has, so a facade does not count.
    private static final String GAME_PROFILE = "com.mojang.authlib.GameProfile";
    private static final String GENUINE = "com.mojang.authlib.Environment";
    private static final boolean PRESENT = find();

    private Authlib() {
    }

    private static boolean find() {
        try {
            ClassLoader loader = Authlib.class.getClassLoader();
            Class.forName(GAME_PROFILE, false, loader);
            Class.forName(GENUINE, false, loader);
            return true;
        } catch (ClassNotFoundException | LinkageError e) {
            Logger.getLogger("Minecraft").warning("Mojang authlib is not on the class path, so "
                    + "CraftPlayer getProfile and the other authlib APIs throw until the server can download it "
                    + "on a later start.");
            return false;
        }
    }

    /** Tells whether authlib is on the class path. */
    public static boolean present() {
        return PRESENT;
    }

    /** Returns the authlib GameProfile of a profile, as CraftPlayer getProfile hands out. */
    public static Object gameProfile(PlayerProfile profile) {
        if (!PRESENT) {
            throw new UnsupportedOperationException("Mojang authlib is not on the class path, the server could not "
                    + "download it from libraries.minecraft.net. Use the PlayerProfile API instead.");
        }
        return AuthlibProfiles.toGameProfile(profile);
    }
}
