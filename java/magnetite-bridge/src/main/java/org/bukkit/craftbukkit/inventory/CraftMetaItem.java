package org.bukkit.craftbukkit.inventory;

import dev.magnetite.bridge.Forwarding;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import org.bukkit.configuration.serialization.DelegateDeserialization;
import org.bukkit.inventory.meta.BlockDataMeta;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.inventory.meta.Repairable;
import org.jspecify.annotations.Nullable;

/** Item meta under its CraftBukkit name. */
@DelegateDeserialization(SerializableMeta.class)
public abstract class CraftMetaItem implements Damageable, Repairable, BlockDataMeta, Forwarding {

    private final InvocationHandler handler;
    private final Method[] methods;

    /** Creates the meta with the methods its class numbers. */
    protected CraftMetaItem(InvocationHandler handler, Method[] methods) {
        this.handler = handler;
        this.methods = methods;
    }

    /** Runs a method by its number. The made classes call it. */
    protected final @Nullable Object run(int method, Object[] args) {
        return Forwarding.invoke(handler, this, methods[method], args);
    }

    @Override
    public final InvocationHandler backing() {
        return handler;
    }

    @Override
    public final void refresh() {
        // Nothing is kept outside the handler.
    }

    @Override
    public abstract CraftMetaItem clone();
}
