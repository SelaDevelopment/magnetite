package dev.magnetite.api;

import java.util.Optional;
import org.bukkit.Bukkit;
import org.bukkit.Server;
import org.bukkit.plugin.RegisteredServiceProvider;
import org.jspecify.annotations.Nullable;

/** Static entry point to the API, found through Bukkit services. Compile only, never shade. */
public final class Magnetite {
    private static volatile @Nullable MagnetiteServer cached;

    private Magnetite() {
    }

    /** Returns the running server, or throws IllegalStateException if not Magnetite. */
    public static MagnetiteServer server() {
        MagnetiteServer server = cached;
        if (server != null) {
            return server;
        }
        Server bukkit = Bukkit.getServer();
        if (bukkit == null) {
            throw new IllegalStateException("No Bukkit server is running");
        }
        return find().orElseThrow(() -> new IllegalStateException(
                "Not running on Magnetite, server is " + bukkit.getName() + " " + bukkit.getVersion()));
    }

    /** Looks up the Magnetite server without throwing, empty when not running on Magnetite. */
    public static Optional<MagnetiteServer> find() {
        MagnetiteServer server = cached;
        if (server != null) {
            return Optional.of(server);
        }
        Server bukkit = Bukkit.getServer();
        if (bukkit == null) {
            return Optional.empty();
        }
        RegisteredServiceProvider<MagnetiteServer> registration =
                bukkit.getServicesManager().getRegistration(MagnetiteServer.class);
        if (registration == null) {
            return Optional.empty();
        }
        server = registration.getProvider();
        cached = server;
        return Optional.of(server);
    }

    /** Tells whether the current server is Magnetite. */
    public static boolean isMagnetite() {
        return find().isPresent();
    }
}
