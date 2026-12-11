package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import org.jspecify.annotations.Nullable;

/** The name to UUID cache Rust keeps in usercache.json, and its profile service lookups. */
public final class NameCache {

    private static final int BY_NAME = 0;
    private static final int BY_ID = 1;
    private static final int LIST = 2;
    private static final int FORMER_NAME = 3;

    /** Runs profile updates off the calling thread, like the Paper profile executor. */
    static final ExecutorService EXECUTOR = Executors.newCachedThreadPool(task -> {
        Thread thread = new Thread(task, "Magnetite Profile Lookup");
        thread.setDaemon(true);
        return thread;
    });

    /** An account, its UUID and its canonical name. */
    public record Account(UUID id, String name) {
    }

    /** A profile from the session server with its signed properties. */
    public record Fetched(UUID id, String name, List<ProfileProperty> properties) {
    }

    private NameCache() {
    }

    /** Tells whether the bound table answers name cache calls. */
    public static boolean available() {
        return HostCall.available();
    }

    private static @Nullable Account account(HostCall.Result r) {
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        String name = in.text();
        return new Account(new UUID(in.i64(), in.i64()), name);
    }

    /** The cached account of a name, expired or not, like the Paper getIfCached, never waiting. */
    public static @Nullable Account cached(String name) {
        if (!available()) {
            return null;
        }
        return account(HostCall.call(HostCall.PROFILE_CACHE, 0, new Wire.Writer().i32(BY_NAME).text(name).toBytes()));
    }

    /** The cached name of an account, never waiting. */
    public static @Nullable String nameOf(UUID id) {
        if (!available()) {
            return null;
        }
        Wire.Writer w = new Wire.Writer().i32(BY_ID).i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits());
        HostCall.Result r = HostCall.call(HostCall.PROFILE_CACHE, 0, w.toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return in.i32() == 0 ? null : in.text();
    }

    /** The accounts the cache file keeps, most recently used first. */
    public static List<Account> entries() {
        List<Account> out = new ArrayList<>();
        if (!available()) {
            return out;
        }
        HostCall.Result r = HostCall.call(HostCall.PROFILE_CACHE, 0, new Wire.Writer().i32(LIST).toBytes());
        if (!r.ok()) {
            return out;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        for (int i = 0; i < n; i++) {
            String name = in.text();
            out.add(new Account(new UUID(in.i64(), in.i64()), name));
        }
        return out;
    }

    /** Fetches a profile with signed textures from the session server, blocking the caller. */
    public static @Nullable Fetched fetch(UUID id) {
        if (!available()) {
            return null;
        }
        Wire.Writer w = new Wire.Writer().i64(id.getMostSignificantBits()).i64(id.getLeastSignificantBits());
        HostCall.Result r = HostCall.call(HostCall.PROFILE_FETCH, 0, w.toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        String name = in.text();
        UUID found = new UUID(in.i64(), in.i64());
        return new Fetched(found, name, PlayerProfiles.readProperties(in));
    }

    /** The former name of a renamed joining player, taken once for the join message. */
    public static @Nullable String takeFormerName(UUID id) {
        if (!available()) {
            return null;
        }
        Wire.Writer w = new Wire.Writer().i32(FORMER_NAME).i64(id.getMostSignificantBits())
                .i64(id.getLeastSignificantBits());
        HostCall.Result r = HostCall.call(HostCall.PROFILE_CACHE, 0, w.toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return in.i32() == 0 ? null : in.text();
    }

    /** Resolves a name like vanilla, where a miss asks the profile service and blocks. */
    public static @Nullable Account lookup(String name) {
        if (!available()) {
            return null;
        }
        return account(HostCall.call(HostCall.PROFILE_LOOKUP, 0, new Wire.Writer().text(name).toBytes()));
    }
}
