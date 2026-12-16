package dev.magnetite.bridge.entity;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import dev.magnetite.bridge.registry.EntryData;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;

/** Sounds, physics and limits that the game gives an entity type. */
final class TypeFacts {

    private static final Map<EntityType, TypeFacts> CACHE = new ConcurrentHashMap<>();

    private final JsonObject data;

    private TypeFacts(JsonObject data) {
        this.data = data;
    }

    /** The facts of a type. */
    static TypeFacts of(EntityType type) {
        TypeFacts known = CACHE.get(type);
        if (known != null) {
            return known;
        }
        TypeFacts facts = new TypeFacts(EntryData.of("entity_type", type.getKey()));
        if (!facts.data.isEmpty()) {
            CACHE.put(type, facts);
        }
        return facts;
    }

    /** One number or the fallback. */
    double number(String key, double fallback) {
        JsonElement value = data.get(key);
        return value == null ? fallback : value.getAsDouble();
    }

    /** One yes or no. */
    boolean flag(String key) {
        JsonElement value = data.get(key);
        return value != null && value.getAsBoolean();
    }

    /** One text or the fallback. */
    String text(String key, String fallback) {
        JsonElement value = data.get(key);
        return value == null ? fallback : value.getAsString();
    }

    /** One sound or the fallback. */
    Sound sound(String key, Sound fallback) {
        NamespacedKey name = NamespacedKey.fromString(text(key, ""));
        Sound sound = name == null ? null : Registry.SOUNDS.get(name);
        return sound == null ? fallback : sound;
    }

    /** Tells whether a list holds a value. */
    boolean lists(String key, String value) {
        JsonElement list = data.get(key);
        return list != null && list.getAsJsonArray().asList().stream().anyMatch(e -> e.getAsString().equals(value));
    }

    /** The key of the item a creative player picks. */
    @Nullable NamespacedKey pick() {
        String key = text("pick", "");
        return key.isEmpty() ? null : NamespacedKey.fromString(key);
    }
}
