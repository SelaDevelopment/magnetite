package dev.magnetite.bridge.plugin;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Function;
import org.jspecify.annotations.Nullable;

/** Map calls of plugins that many threads make at once. */
public final class PluginMaps {

    private PluginMaps() {
    }

    /** Returns the value of a key or computes it. A known value of a concurrent map comes back without a lock. */
    public static <K, V> @Nullable V computeIfAbsent(Map<K, V> map, K key, Function<? super K, ? extends V> make) {
        if (map.getClass() == ConcurrentHashMap.class && make != null) {
            V known = map.get(key);
            if (known != null) {
                return known;
            }
        }
        return map.computeIfAbsent(key, make);
    }
}
