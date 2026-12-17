package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.bootstrap.EntryShape.Field;
import io.papermc.paper.registry.data.TimelineRegistryEntry.TimeMarker;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.LinkedHashMap;
import java.util.Map;
import net.kyori.adventure.key.Key;
import org.jspecify.annotations.Nullable;

/** The builder of one registry entry. It keeps the JSON of the data file so unknown fields survive. */
final class EntryBuilder implements InvocationHandler {

    private static final String MARKERS = "time_markers";

    private final EntryShape shape;
    private final JsonObject data;
    private final Object proxy;

    EntryBuilder(EntryShape shape, JsonObject data) {
        this.shape = shape;
        this.data = data;
        Class<?> type = shape.builder();
        this.proxy = Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, this);
    }

    /** The builder as the API knows it. */
    Object builder() {
        return proxy;
    }

    /** The finished data. It fails while a needed field is missing. */
    JsonObject finish() {
        shape.fields().values().forEach(this::value);
        return data;
    }

    @Override
    public @Nullable Object invoke(Object self, Method method, Object @Nullable [] args) throws Throwable {
        String name = method.getName();
        if (method.getDeclaringClass() == Object.class) {
            return switch (name) {
                case "equals" -> args != null && self == args[0];
                case "hashCode" -> System.identityHashCode(self);
                default -> shape.builder().getName() + data;
            };
        }
        if (method.isDefault()) {
            return InvocationHandler.invokeDefault(self, method, args);
        }
        Field field = shape.fields().get(name);
        if (args == null) {
            return field == null ? marker(self, name) : value(field);
        }
        if (field == null) {
            if (args.length != 3) {
                throw new UnsupportedOperationException(method.toString());
            }
            mark((Key) args[0], (Integer) args[1], (Boolean) args[2]);
            return self;
        }
        Object value = args[0];
        if (value == null && (field.needed() || field.fallback() != null)) {
            throw new IllegalArgumentException("argument " + name + " cannot be null");
        }
        set(field.path(), value == null ? null : field.conversion().write().apply(value));
        return self;
    }

    private @Nullable Object value(Field field) {
        JsonElement found = data;
        for (String step : field.path().split("\\.")) {
            found = found == null ? null : found.getAsJsonObject().get(step);
        }
        if (found != null) {
            return field.conversion().read().apply(found);
        }
        if (field.needed()) {
            throw new IllegalStateException(field.name() + " has not been configured");
        }
        return field.fallback();
    }

    private void set(String path, @Nullable JsonElement value) {
        int dot = path.indexOf('.');
        JsonObject at = data;
        if (dot >= 0) {
            String outer = path.substring(0, dot);
            if (!data.has(outer)) {
                data.add(outer, new JsonObject());
            }
            at = data.getAsJsonObject(outer);
        }
        String name = path.substring(dot + 1);
        if (value == null) {
            at.remove(name);
        } else {
            at.add(name, value);
        }
    }

    // Timelines have a map of markers beside their plain fields.
    private Object marker(Object self, String method) {
        if (method.equals("clearPeriodTicks")) {
            data.remove("period_ticks");
            return self;
        }
        if (!method.equals("timeMarkers")) {
            throw new UnsupportedOperationException(method);
        }
        Map<Key, TimeMarker> out = new LinkedHashMap<>();
        if (data.has(MARKERS)) {
            data.getAsJsonObject(MARKERS).asMap().forEach((key, marker) -> {
                boolean plain = marker instanceof JsonPrimitive;
                JsonObject full = plain ? new JsonObject() : marker.getAsJsonObject();
                JsonElement shown = full.get("show_in_commands");
                out.put(Key.key(key), TimeMarker.of((plain ? marker : full.get("ticks")).getAsInt(),
                        shown != null && shown.getAsBoolean()));
            });
        }
        return Map.copyOf(out);
    }

    private void mark(Key key, int ticks, boolean shown) {
        if (!data.has(MARKERS)) {
            data.add(MARKERS, new JsonObject());
        }
        JsonObject marker = new JsonObject();
        marker.addProperty("ticks", ticks);
        marker.addProperty("show_in_commands", shown);
        data.getAsJsonObject(MARKERS).add(key.asString(), marker);
    }
}
