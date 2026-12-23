package org.bukkit.craftbukkit.inventory;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.Forwarding;
import dev.magnetite.bridge.base.ForwardingSkullMeta;
import dev.magnetite.bridge.vanilla.SkullProfiles;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import net.minecraft.world.item.component.ResolvableProfile;
import org.bukkit.configuration.serialization.DelegateDeserialization;
import org.bukkit.inventory.meta.SkullMeta;
import org.jspecify.annotations.Nullable;

/** Skull meta as a real class. */
@SuppressWarnings({"deprecation", "removal"})
@DelegateDeserialization(SerializableMeta.class)
public final class CraftMetaSkull extends ForwardingSkullMeta implements Forwarding {

    private static final Method GET_PROFILE = Forwarding.method(SkullMeta.class, "getPlayerProfile");
    private static final Method SET_PROFILE = Forwarding.method(SkullMeta.class, "setOwnerProfile",
            org.bukkit.profile.PlayerProfile.class);
    private static final Method EQUALS = Forwarding.method(Object.class, "equals", Object.class);
    private static final Method HASH_CODE = Forwarding.method(Object.class, "hashCode");
    private static final Method TO_STRING = Forwarding.method(Object.class, "toString");

    private final InvocationHandler handler;
    // The game profile of the head or the Minecraft value around it.
    private @Nullable Object profile;
    // The profile the handler holds.
    private @Nullable Object held;

    /** Wraps an item meta handler. */
    public CraftMetaSkull(InvocationHandler handler) {
        this.handler = handler;
        load();
    }

    // The CraftBukkit setter plugins call by reflection.
    private void setProfile(@Nullable GameProfile profile) {
        this.profile = profile;
        store();
    }

    // The setter of current versions.
    private void setProfile(@Nullable ResolvableProfile profile) {
        this.profile = profile;
        store();
    }

    // Writes a profile a plugin put in the field into the meta.
    private void store() {
        Object current = profile;
        if (current != held) {
            Forwarding.invoke(handler, this, SET_PROFILE, new Object[] {SkullProfiles.bukkit(current)});
            held = current;
        }
    }

    // Reads the profile of the meta into the field.
    private void load() {
        profile = SkullProfiles.field(Forwarding.invoke(handler, this, GET_PROFILE, new Object[0]));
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
