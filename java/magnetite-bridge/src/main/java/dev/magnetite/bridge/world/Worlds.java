package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Raid;

/** Which Rust world each player is in. Answers are cached for one tick. */
public final class Worlds {

    private record Entry(long tick, int world) {
    }

    private static final Map<Integer, Entry> CACHE = new ConcurrentHashMap<>();

    private Worlds() {
    }

    /** Wraps a raid record an event sent. */
    public static Raid raid(MagnetiteWorld world, Wire.Reader in) {
        return MagnetiteRaid.fromRecord(world, in);
    }

    /** Returns the Rust world id of a player. */
    public static int playerWorld(int player) {
        if (!HostCall.available()) {
            return 0;
        }
        long tick = Native.currentTick();
        Entry known = CACHE.get(player);
        if (known != null && known.tick() == tick) {
            return known.world();
        }
        HostCall.Result r = HostCall.call(HostCall.PLAYER_WORLD, 0, new Wire.Writer().i32(player).toBytes());
        int world = r.ok() ? r.reader().i32() : 0;
        CACHE.put(player, new Entry(tick, world));
        return world;
    }

    /** Drops the cached world of a player who left. */
    public static void forget(int player) {
        CACHE.remove(player);
    }

    /** Forgets the cached answer of a player, after a change of world. */
    public static void changed(int player) {
        CACHE.remove(player);
    }
}
