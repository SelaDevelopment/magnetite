package dev.magnetite.bridge.registry;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.NamespacedKey;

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
}
