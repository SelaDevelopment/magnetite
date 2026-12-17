package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.registry.set.RegistrySet;
import io.papermc.paper.registry.tag.TagKey;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.key.Key;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** The data files of registry entries as the host loaded them. */
public final class EntryData {

    private static final int ENTRY = 17;
    private static final Map<String, JsonObject> CACHE = new ConcurrentHashMap<>();

    private EntryData() {
    }

    /** Reads the data of an entry. It is empty when the host has none. */
    public static JsonObject of(String registry, NamespacedKey key) {
        String at = registry + " " + key;
        JsonObject known = CACHE.get(at);
        if (known != null) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(ENTRY).text(registry).text(key.toString()).toBytes());
        String json = r.ok() ? r.reader().text() : "";
        if (json.isEmpty()) {
            return new JsonObject();
        }
        JsonObject data = JsonParser.parseString(json).getAsJsonObject();
        CACHE.put(at, data);
        return data;
    }

    /** Reads every entry again after plugins changed them. */
    static void forget() {
        CACHE.clear();
    }

    /** Reads a tag or a list of entries as data files write them. */
    static <T extends Keyed> RegistryKeySet<T> keySet(RegistryKey<T> registry, @Nullable JsonElement value) {
        if (value == null) {
            return RegistrySet.keySet(registry, List.of());
        }
        if (value.isJsonPrimitive() && value.getAsString().startsWith("#")) {
            NamespacedKey tag = Objects.requireNonNull(NamespacedKey.fromString(value.getAsString().substring(1)));
            return RegistryAccess.registryAccess().getRegistry(registry).getTag(TagKey.create(registry, tag));
        }
        List<TypedKey<T>> keys = new ArrayList<>();
        for (JsonElement name : value.isJsonArray() ? value.getAsJsonArray().asList() : List.of(value)) {
            keys.add(TypedKey.create(registry, Key.key(name.getAsString())));
        }
        return RegistrySet.keySet(registry, keys);
    }
}
