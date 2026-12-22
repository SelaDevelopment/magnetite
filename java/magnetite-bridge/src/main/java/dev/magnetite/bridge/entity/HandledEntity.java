package dev.magnetite.bridge.entity;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** An entity whose methods run in a handler unless its class writes them. */
public abstract class HandledEntity implements Entity {

    private static final Method[] NONE = {};

    private final @Nullable InvocationHandler handler;
    private final Method[] methods;

    /** Creates an entity whose class writes every method. */
    protected HandledEntity() {
        this.handler = null;
        this.methods = NONE;
    }

    /** Creates an entity with the methods its class numbers. */
    protected HandledEntity(InvocationHandler handler, Method[] methods) {
        this.handler = handler;
        this.methods = methods;
    }

    /** Runs a method by its number. The made classes call it. */
    protected final @Nullable Object run(int method, Object[] args) throws Throwable {
        if (handler == null) {
            throw new IllegalStateException("This entity has no handler");
        }
        return handler.invoke(this, methods[method], args);
    }

    /** Returns the handler of an entity the bridge made. */
    public static @Nullable InvocationHandler handlerOf(@Nullable Object entity) {
        return entity instanceof HandledEntity handled ? handled.handler : null;
    }
}
