package dev.magnetite.bridge.world;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** Block data whose methods run in a handler, the parent of the classes BlockDataClasses makes. */
public abstract class HandledBlockData implements BlockData {

    private final InvocationHandler handler;
    private final Method[] methods;

    /** Creates the data with the methods its class numbers. */
    protected HandledBlockData(InvocationHandler handler, Method[] methods) {
        this.handler = handler;
        this.methods = methods;
    }

    /** Runs a method by its number. The made classes call it. */
    protected final @Nullable Object run(int method, Object[] args) throws Throwable {
        return handler.invoke(this, methods[method], args);
    }

    /** Returns the handler of block data the bridge made, null for anything else. */
    static @Nullable InvocationHandler handlerOf(@Nullable Object data) {
        return data instanceof HandledBlockData handled ? handled.handler : null;
    }

    @Override
    public abstract BlockData clone();
}
