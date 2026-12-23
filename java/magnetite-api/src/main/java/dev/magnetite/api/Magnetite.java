package dev.magnetite.api;

import java.util.Optional;
import org.bukkit.Bukkit;
import org.bukkit.Server;

/** Static entry point to the API. */
public final class Magnetite {
    private Magnetite() {
    }

    /** Returns the running server. */
    public static MagnetiteServer server() {
        Server bukkit = Bukkit.getServer();
        if (bukkit == null) {
            throw new IllegalStateException("No Bukkit server is running");
        }
        return find().orElseThrow(() -> new IllegalStateException(
                "Not running on Magnetite, server is " + bukkit.getName() + " " + bukkit.getVersion()));
    }

    /** Looks up the Magnetite server without throwing. */
    public static Optional<MagnetiteServer> find() {
        return Bukkit.getServer() instanceof MagnetiteHost host ? Optional.of(host.magnetite()) : Optional.empty();
    }

    /** Tells whether the current server is Magnetite. */
    public static boolean isMagnetite() {
        return find().isPresent();
    }
}
