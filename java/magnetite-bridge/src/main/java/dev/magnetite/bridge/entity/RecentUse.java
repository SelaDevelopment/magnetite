package dev.magnetite.bridge.entity;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** Holds values for some time after their last use. */
final class RecentUse<K, V> {

    private final int span;
    private volatile Map<K, V> now = new ConcurrentHashMap<>();
    private volatile Map<K, V> before = Map.of();
    private int ticks;

    /** Holds values for one to two spans of ticks. */
    RecentUse(int span) {
        this.span = span;
    }

    /** Records a use of a value. */
    void use(K key, V value) {
        Map<K, V> held = now;
        if (held.get(key) != value) {
            held.put(key, value);
        }
    }

    /** Tells whether a value is still held. */
    boolean holds(V value) {
        return now.containsValue(value) || before.containsValue(value);
    }

    /** Counts a tick and lets old values go. */
    void tick() {
        if (++ticks >= span) {
            ticks = 0;
            before = now;
            now = new ConcurrentHashMap<>();
        }
    }
}
