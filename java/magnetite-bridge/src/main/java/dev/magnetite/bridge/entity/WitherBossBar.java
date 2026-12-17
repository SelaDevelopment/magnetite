package dev.magnetite.bridge.entity;

import org.jspecify.annotations.Nullable;

/** The boss bar of a wither. */
final class WitherBossBar extends ServerBossBar {

    private final int id;

    WitherBossBar(int id) {
        this.id = id;
    }

    @Override
    @Nullable Object get(String key) {
        return MobState.get(id, key);
    }

    @Override
    void set(String key, @Nullable Object value) {
        MobState.set(id, key, value);
    }

    @Override
    public boolean equals(@Nullable Object o) {
        return o instanceof WitherBossBar b && b.id == id;
    }

    @Override
    public int hashCode() {
        return id;
    }

    @Override
    public String toString() {
        return "WitherBossBar{" + id + "}";
    }
}
