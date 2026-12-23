package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Epoch;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Raid;

/** Which Rust world each player is in. Answers are cached for one tick. */
public final class Worlds {

    private record Entry(long readAt, int world) {
    }

    private static final Map<Integer, Entry> CACHE = new ConcurrentHashMap<>();

    // When the worlds of all players were read last.
    private static volatile long learnedAt = -1;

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
        long now = Epoch.now();
        Entry known = CACHE.get(player);
        if (known != null && known.readAt() == now) {
            return known.world();
        }
        HostCall.Result r = HostCall.call(HostCall.PLAYER_WORLD, 0, new Wire.Writer().i32(player).toBytes());
        int world = r.ok() ? r.reader().i32() : 0;
        CACHE.put(player, new Entry(now, world));
        return world;
    }

    /** Reads the worlds of all players with one call. */
    static void learnPlayers() {
        long now = Epoch.now();
        if (learnedAt == now || !HostCall.available()) {
            return;
        }
        HostCall.Result r = HostCall.call(HostCall.PLAYER_WORLD, 0, new Wire.Writer().i32(-1).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            for (int i = in.i32(); i > 0; i--) {
                CACHE.put(in.i32(), new Entry(now, in.i32()));
            }
            learnedAt = now;
        }
    }

    /** Drops the cached world of a player who left. */
    public static void forget(int player) {
        CACHE.remove(player);
    }

    /** Forgets the cached answer of a player. */
    public static void changed(int player) {
        CACHE.remove(player);
    }
}
