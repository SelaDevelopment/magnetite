package org.bukkit.craftbukkit.entity;

import dev.magnetite.bridge.entity.HandledEntity;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;

/** An entity under its CraftBukkit name. */
public abstract class CraftEntity extends HandledEntity {

    /** Creates an entity whose class writes every method. */
    protected CraftEntity() {
    }

    /** Creates an entity with the methods its class numbers. */
    protected CraftEntity(InvocationHandler handler, Method[] methods) {
        super(handler, methods);
    }
}
