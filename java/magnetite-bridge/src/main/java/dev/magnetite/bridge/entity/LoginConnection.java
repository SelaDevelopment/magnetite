package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.Wire;
import io.papermc.paper.connection.PlayerLoginConnection;
import java.util.Objects;

/** A connection in the login phase. */
public final class LoginConnection extends PendingConnection implements PlayerLoginConnection {

    private LoginConnection(Caller caller) {
        super(caller);
    }

    /** Reads a connection that logs in. */
    public static LoginConnection open(Wire.Reader in) {
        Caller caller = Caller.read(in);
        PendingConnection now = of(caller.id());
        if (now instanceof LoginConnection login && login.caller.profile().equals(caller.profile())) {
            return login;
        }
        return begin(new LoginConnection(caller));
    }

    /** The host name the client typed. */
    public String hostname() {
        return caller.host();
    }

    @Override
    public PlayerProfile getAuthenticatedProfile() {
        return caller.profile().clone();
    }

    @Override
    public PlayerProfile getUnsafeProfile() {
        return MagnetitePlayerProfile.of(Objects.requireNonNull(caller.profile().getId()), getAuthenticatedProfile().getName());
    }
}
