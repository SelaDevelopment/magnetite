package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** When a player first and last played and where its save left it. */
record PlayTimes(boolean returning, long first, long last, long login, long seen, @Nullable String name,
        @Nullable Location place) {

    private static final int TIMES = 3;
    private static final int SAVED = 4;

    private static final PlayTimes NONE = new PlayTimes(false, 0, 0, 0, 0, null, null);

    /** Reads the times of an account. */
    static PlayTimes of(UUID uuid) {
        HostCall.Result r = HostCall.ask(HostCall.OFFLINE_PLAYER, 0, new Wire.Writer().i32(TIMES)
                .i64(uuid.getMostSignificantBits()).i64(uuid.getLeastSignificantBits()).toBytes());
        if (!r.ok()) {
            return NONE;
        }
        Wire.Reader in = r.reader();
        boolean returning = in.i32() != 0;
        long first = in.i64();
        long last = in.i64();
        long login = in.i64();
        long seen = in.i64();
        String name = in.text();
        Location place = null;
        if (in.i32() != 0) {
            NamespacedKey world = NamespacedKey.fromString(in.text());
            place = new Location(world == null ? null : Bukkit.getWorld(world), number(in), number(in), number(in),
                    (float) number(in), (float) number(in));
        }
        return new PlayTimes(returning, first, last, login, seen, name.isEmpty() ? null : name, place);
    }

    private static double number(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    /** The accounts with a save. */
    static List<UUID> saved() {
        List<UUID> out = new ArrayList<>();
        HostCall.Result r = HostCall.ask(HostCall.OFFLINE_PLAYER, 0, new Wire.Writer().i32(SAVED).i64(0).i64(0).toBytes());
        if (r.ok()) {
            Wire.Reader in = r.reader();
            for (int left = in.i32(); left > 0; left--) {
                out.add(new UUID(in.i64(), in.i64()));
            }
        }
        return out;
    }
}
