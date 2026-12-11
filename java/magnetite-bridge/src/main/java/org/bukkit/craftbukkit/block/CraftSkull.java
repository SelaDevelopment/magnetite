package org.bukkit.craftbukkit.block;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.Forwarding;
import dev.magnetite.bridge.base.ForwardingSkull;
import dev.magnetite.bridge.entity.AuthlibProfiles;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import org.bukkit.block.Skull;
import org.jspecify.annotations.Nullable;

/** The head block state as a real class, so plugins can reflect on its profile field. */
@SuppressWarnings({"deprecation", "removal"})
public final class CraftSkull extends ForwardingSkull implements Forwarding {

    private static final Method GET_PROFILE = Forwarding.method(Skull.class, "getPlayerProfile");
    private static final Method SET_PROFILE = Forwarding.method(Skull.class, "setOwnerProfile",
            org.bukkit.profile.PlayerProfile.class);
    private static final Method EQUALS = Forwarding.method(Object.class, "equals", Object.class);
    private static final Method HASH_CODE = Forwarding.method(Object.class, "hashCode");
    private static final Method TO_STRING = Forwarding.method(Object.class, "toString");

    private final InvocationHandler handler;
    // The game profile of the head, which plugins read and replace by reflection.
    private @Nullable GameProfile profile;
    // The profile the handler holds, to tell a reflective write apart.
    private @Nullable GameProfile held;

    /** Wraps a block state handler. */
    public CraftSkull(InvocationHandler handler) {
        this.handler = handler;
    }

    // A CraftBukkit shaped setter for plugins that call it by reflection.
    private void setProfile(@Nullable GameProfile profile) {
        this.profile = profile;
        store();
    }

    // Writes a profile a plugin put in the field into the state.
    private void store() {
        GameProfile current = profile;
        if (current != held) {
            Object bukkit = current == null ? null : AuthlibProfiles.fromGameProfile(current);
            Forwarding.invoke(handler, this, SET_PROFILE, new Object[] {bukkit});
            held = current;
        }
    }

    // Reads the profile of the state into the field.
    private void load() {
        Object current = Forwarding.invoke(handler, this, GET_PROFILE, new Object[0]);
        profile = current instanceof PlayerProfile p ? AuthlibProfiles.toGameProfile(p) : null;
        held = profile;
    }

    @Override
    protected @Nullable Object forward(Method method, Object[] args) {
        store();
        Object result = Forwarding.invoke(handler, this, method, args);
        if (method.getName().startsWith("set")) {
            load();
        }
        return result;
    }

    @Override
    public InvocationHandler backing() {
        store();
        return handler;
    }

    @Override
    public void refresh() {
        load();
    }

    @Override
    public boolean equals(@Nullable Object obj) {
        return Boolean.TRUE.equals(forward(EQUALS, new Object[] {obj}));
    }

    @Override
    public int hashCode() {
        return forward(HASH_CODE, new Object[0]) instanceof Integer hash ? hash : 0;
    }

    @Override
    public String toString() {
        return String.valueOf(forward(TO_STRING, new Object[0]));
    }
}
