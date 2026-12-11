package dev.magnetite.bridge.registry;

import java.lang.reflect.Field;
import java.lang.reflect.ParameterizedType;
import java.lang.reflect.Type;
import org.jspecify.annotations.Nullable;

/** Reads facts from paper-api constant declarations without running class initializers. */
final class ApiConstants {

    private ApiConstants() {
    }

    /** Returns the declared type of a constant. */
    static @Nullable Class<?> fieldType(Class<?> holder, String field) {
        try {
            return holder.getDeclaredField(field).getType();
        } catch (NoSuchFieldException | LinkageError e) {
            return null;
        }
    }

    /** Returns the first type argument of a constant, such as the meta interface of an item. */
    static @Nullable Class<?> typeArgument(Class<?> holder, String field) {
        try {
            Field declared = holder.getDeclaredField(field);
            Type generic = declared.getGenericType();
            if (generic instanceof ParameterizedType parameterized) {
                Type argument = parameterized.getActualTypeArguments()[0];
                if (argument instanceof Class<?> type) {
                    return type;
                }
                if (argument instanceof ParameterizedType nested && nested.getRawType() instanceof Class<?> raw) {
                    return raw;
                }
            }
        } catch (NoSuchFieldException | LinkageError e) {
            return null;
        }
        return null;
    }
}
