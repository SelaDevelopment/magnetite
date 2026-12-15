package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.destroystokyo.paper.profile.ProfileProperty;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.UUID;
import org.jspecify.annotations.Nullable;

/** The profile host call for client visible properties and the PROXY header address. */
public final class PlayerProfiles {

    static final int GET = 0;
    static final int SET = 1;
    static final int HAPROXY = 2;

    private PlayerProfiles() {
    }

    private static Wire.Writer request(int id, int op) {
        return new Wire.Writer().i32(id).i32(op);
    }

    /** Writes profile properties, each name, value and an optional signature. */
    public static Wire.Writer writeProperties(Wire.Writer w, Collection<ProfileProperty> properties) {
        w.i32(properties.size());
        for (ProfileProperty p : properties) {
            w.text(p.getName()).text(p.getValue());
            String signature = p.getSignature();
            if (signature != null) {
                w.i32(1).text(signature);
            } else {
                w.i32(0);
            }
        }
        return w;
    }

    /** Reads an address that may be missing. */
    public static @Nullable InetSocketAddress readAddress(Wire.Reader in) {
        return in.i32() == 0 ? null : new InetSocketAddress(InetAddress.ofLiteral(in.text()), in.i32());
    }

    /** Reads profile properties. */
    public static List<ProfileProperty> readProperties(Wire.Reader in) {
        int n = in.i32();
        List<ProfileProperty> out = new ArrayList<>(Math.max(n, 0));
        for (int i = 0; i < n; i++) {
            String name = in.text();
            String value = in.text();
            String signature = in.i32() != 0 ? in.text() : null;
            out.add(new ProfileProperty(name, value, signature));
        }
        return out;
    }

    /** Reads a profile answer. */
    static MagnetitePlayerProfile readProfile(Wire.Reader in) {
        String name = in.text();
        UUID id = new UUID(in.i64(), in.i64());
        MagnetitePlayerProfile profile = MagnetitePlayerProfile.of(id, name);
        profile.setProperties(readProperties(in));
        return profile;
    }

    /** The profile of an online player with the properties clients see. */
    static PlayerProfile live(int id, UUID uuid, String name) {
        if (HostCall.available()) {
            HostCall.Result r = HostCall.call(HostCall.PLAYER_LINK, 0, request(id, GET).toBytes());
            if (r.ok()) {
                return readProfile(r.reader());
            }
        }
        return MagnetitePlayerProfile.of(uuid, name);
    }

    /** Gives a player new profile properties. */
    static boolean set(int id, PlayerProfile profile) {
        if (!HostCall.available()) {
            return false;
        }
        Wire.Writer w = writeProperties(request(id, SET), profile.getProperties());
        return HostCall.call(HostCall.PLAYER_LINK, 0, w.toBytes()).ok();
    }

    /** The proxy address of the PROXY protocol header of a connection. */
    static @Nullable InetSocketAddress haproxy(int id) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.PLAYER_LINK, 0, request(id, HAPROXY).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        if (in.i32() == 0) {
            return null;
        }
        return new InetSocketAddress(in.text(), in.i32());
    }
}
