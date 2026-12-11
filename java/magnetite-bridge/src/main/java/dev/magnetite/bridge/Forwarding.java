package dev.magnetite.bridge;

import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.UndeclaredThrowableException;
import org.jspecify.annotations.Nullable;

/** A real class standing in for a dynamic proxy, so plugins can reflect on its fields. */
public interface Forwarding {

    /** Returns the handler behind the object, after taking in what plugins set by reflection. */
    InvocationHandler backing();

    /** Reads the reflected fields again from the handler, once it holds its data. */
    void refresh();

    /** Calls a handler the way a proxy does, with unchecked exceptions passed through. */
    static @Nullable Object invoke(InvocationHandler handler, Object self, Method method, Object[] args) {
        try {
            return handler.invoke(self, method, args);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable t) {
            throw new UndeclaredThrowableException(t);
        }
    }

    /** Looks up a public method for forwarding. */
    static Method method(Class<?> owner, String name, Class<?>... params) {
        try {
            return owner.getMethod(name, params);
        } catch (NoSuchMethodException e) {
            throw new IllegalStateException("missing " + owner.getName() + "." + name, e);
        }
    }
}
