package dev.magnetite.bridge.server;

import java.util.Objects;
import java.util.concurrent.atomic.AtomicReferenceArray;
import java.util.function.Function;

/** Remembers the last results of a function that always gives the same result for equal input. */
final class LastUsed<K, V> {

    private static final int SIZE = 256;

    private record Entry<K, V>(K key, V value) {
    }

    private final AtomicReferenceArray<Entry<K, V>> entries = new AtomicReferenceArray<>(SIZE);
    private final Function<K, V> make;

    LastUsed(Function<K, V> make) {
        this.make = make;
    }

    V get(K key) {
        int hash = Objects.hashCode(key);
        int slot = (hash ^ hash >>> 16) & SIZE - 1;
        Entry<K, V> known = entries.get(slot);
        if (known != null && known.key().equals(key)) {
            return known.value();
        }
        V value = make.apply(key);
        entries.set(slot, new Entry<>(key, value));
        return value;
    }
}
