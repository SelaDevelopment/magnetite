package dev.magnetite.bridge.tile;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import org.jspecify.annotations.Nullable;

/** Text components in the form saved block entity data holds them. */
public final class ComponentTags {

    private ComponentTags() {
    }

    /** Returns a component as a saved tag, a string for plain text and the JSON structure otherwise. */
    public static Object toTag(Component c) {
        JsonElement json = JsonParser.parseString(Text.toJson(c));
        if (json instanceof JsonPrimitive p && p.isString()) {
            return p.getAsString();
        }
        if (json instanceof JsonObject o && o.size() == 1 && o.has("text")) {
            return o.get("text").getAsString();
        }
        return fromJson(json);
    }

    private static Object fromJson(JsonElement e) {
        if (e instanceof JsonObject o) {
            Map<String, Object> out = Nbt.compound();
            o.entrySet().forEach(en -> out.put(en.getKey(), fromJson(en.getValue())));
            return out;
        }
        if (e instanceof JsonArray a) {
            List<Object> out = new ArrayList<>();
            a.forEach(x -> out.add(fromJson(x)));
            return out;
        }
        JsonPrimitive p = e.getAsJsonPrimitive();
        if (p.isBoolean()) {
            return (byte) (p.getAsBoolean() ? 1 : 0);
        }
        if (p.isNumber()) {
            return p.getAsDouble();
        }
        return p.getAsString();
    }

    private static JsonElement toJson(Object tag) {
        if (tag instanceof Map<?, ?> m) {
            JsonObject o = new JsonObject();
            m.forEach((k, v) -> o.add((String) k, toJson(v)));
            return o;
        }
        if (tag instanceof List<?> l) {
            JsonArray a = new JsonArray();
            l.forEach(x -> a.add(toJson(x)));
            return a;
        }
        if (tag instanceof Number n) {
            return new JsonPrimitive(n);
        }
        return new JsonPrimitive(String.valueOf(tag));
    }

    /** Returns the component of a saved tag, empty without one. */
    public static Component fromTag(@Nullable Object tag) {
        if (tag == null) {
            return Component.empty();
        }
        if (tag instanceof String s) {
            return Component.text(s);
        }
        return Text.fromJson(toJson(tag).toString());
    }
}
