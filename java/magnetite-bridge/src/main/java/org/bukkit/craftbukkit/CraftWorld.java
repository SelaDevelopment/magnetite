package org.bukkit.craftbukkit;

import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.base.AbstractWorld;
import dev.magnetite.bridge.vanilla.WorldLevel;
import net.minecraft.server.level.ServerLevel;
import org.jspecify.annotations.Nullable;

/** A world under its CraftBukkit name, with the Minecraft level behind it. */
public abstract class CraftWorld extends AbstractWorld {

    private final Object handleLock = new Object();
    private volatile @Nullable ServerLevel handle;

    /** Returns the Minecraft level, whose registries and players follow the server. */
    public ServerLevel getHandle() {
        if (!VanillaMode.ready()) {
            throw new UnsupportedOperationException(VanillaMode.ABSENT);
        }
        synchronized (handleLock) {
            ServerLevel known = WorldLevel.current(this, handle);
            handle = known;
            return known;
        }
    }
}
