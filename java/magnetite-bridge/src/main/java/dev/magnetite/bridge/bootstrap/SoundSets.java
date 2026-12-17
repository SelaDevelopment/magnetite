package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.lang.reflect.Proxy;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;

/** The sound sets of animal variants. Every getter is one sound of the data file. */
final class SoundSets {

    private SoundSets() {
    }

    /** The conversion of one kind of sound set. */
    static Conversion of(Class<?> type) {
        Map<String, Method> sounds = new HashMap<>();
        for (Method method : type.getMethods()) {
            if (Modifier.isAbstract(method.getModifiers())) {
                sounds.put(method.getName().replaceAll("([A-Z])", "_$1").toLowerCase(Locale.ROOT), method);
            }
        }
        return new Conversion(v -> write(sounds, v), v -> read(type, sounds, v.getAsJsonObject()));
    }

    private static JsonElement write(Map<String, Method> sounds, Object set) {
        JsonObject out = new JsonObject();
        sounds.forEach((name, getter) -> {
            try {
                out.add(name, Conversion.sound(getter.invoke(set)));
            } catch (ReflectiveOperationException e) {
                throw new IllegalArgumentException("Cannot read the sound " + name, e);
            }
        });
        return out;
    }

    private static Object read(Class<?> type, Map<String, Method> sounds, JsonObject data) {
        Map<String, Object> values = new HashMap<>();
        sounds.forEach((name, getter) -> values.put(getter.getName(), Conversion.holder(data.get(name))));
        return Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, (proxy, method, args) ->
                switch (method.getName()) {
                    case "equals" -> proxy == args[0];
                    case "hashCode" -> System.identityHashCode(proxy);
                    case "toString" -> type.getSimpleName() + values;
                    default -> values.get(method.getName());
                });
    }
}
