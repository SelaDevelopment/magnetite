package org.bukkit.craftbukkit;

import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.base.AbstractWorld;
import dev.magnetite.bridge.vanilla.WorldLevel;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.Level;
import org.jspecify.annotations.Nullable;

/** A world under its CraftBukkit name. */
public abstract class CraftWorld extends AbstractWorld {

    private final Object handleLock = new Object();
    private volatile @Nullable ServerLevel handle;

    /** Returns the world of a level. */
    public static CraftWorld of(Level level) {
        if (level instanceof WorldLevel live && live.getWorld() instanceof CraftWorld world) {
            return world;
        }
        throw new IllegalArgumentException("The level belongs to no world of this server");
    }

    /** Returns the Minecraft level. */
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
