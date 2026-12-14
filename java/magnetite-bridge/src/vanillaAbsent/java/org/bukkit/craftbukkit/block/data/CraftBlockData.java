package org.bukkit.craftbukkit.block.data;

import dev.magnetite.bridge.world.HandledBlockData;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;

/** Block data under its CraftBukkit name, used only without Mojang's server jar. */
public abstract class CraftBlockData extends HandledBlockData {

    /** Creates the data with the methods its class numbers. */
    protected CraftBlockData(InvocationHandler handler, Method[] methods) {
        super(handler, methods);
    }
}
