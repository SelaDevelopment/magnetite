package org.bukkit.craftbukkit.entity;

import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.entity.HandledEntity;
import dev.magnetite.bridge.vanilla.LiveEntity;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import net.minecraft.world.entity.Entity;
import org.jspecify.annotations.Nullable;

/** An entity under its CraftBukkit name. */
public abstract class CraftEntity extends HandledEntity {

    private volatile @Nullable LiveEntity live;

    /** Creates an entity whose class writes every method. */
    protected CraftEntity() {
    }

    /** Creates an entity with the methods its class numbers. */
    protected CraftEntity(InvocationHandler handler, Method[] methods) {
        super(handler, methods);
    }

    /** Returns a Minecraft entity with the data of this one. Changes to it stay in the copy. */
    public Entity getHandle() {
        if (!VanillaMode.ready()) {
            throw new UnsupportedOperationException(VanillaMode.ABSENT);
        }
        synchronized (this) {
            LiveEntity known = live;
            if (known == null) {
                known = new LiveEntity(this);
                live = known;
            }
            return known.current();
        }
    }

    /** Sets the Minecraft entity this one came from. */
    public final synchronized void adopt(Entity made) {
        live = new LiveEntity(this, made);
    }
}
