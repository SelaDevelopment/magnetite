package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** The boss bar of a raid. */
public final class RaidBossBar extends ServerBossBar {

    private static final int BAR = 3;

    private final int world;
    private final int raid;

    /** The bar of a raid in a world by its Rust id. */
    public RaidBossBar(int world, int raid) {
        this.world = world;
        this.raid = raid;
    }

    private Wire.Writer call(String key, boolean write) {
        return new Wire.Writer().i32(BAR).i32(raid).text(key).i32(write ? 1 : 0);
    }

    @Override
    @Nullable Object get(String key) {
        HostCall.Result r = HostCall.call(HostCall.RAIDS, world, call(key, false).toBytes());
        return r.ok() ? MobState.value(r.reader()) : null;
    }

    @Override
    void set(String key, @Nullable Object value) {
        HostCall.call(HostCall.RAIDS, world, MobState.value(call(key, true), value).toBytes());
    }

    @Override
    public boolean equals(@Nullable Object o) {
        return o instanceof RaidBossBar b && b.world == world && b.raid == raid;
    }

    @Override
    public int hashCode() {
        return world * 31 + raid;
    }

    @Override
    public String toString() {
        return "RaidBossBar{" + raid + "}";
    }
}
