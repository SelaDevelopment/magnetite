package dev.magnetite.api.threading;

import java.util.Optional;
import org.bukkit.plugin.Plugin;

/** Thread and lease introspection. Cheap and callable from any thread. */
public interface ThreadingService {

    /** Returns the kind of thread the caller is on. */
    ExecutionContext context();

    /** Tells whether the caller is the Server thread. Matches the Bukkit primary thread check. */
    boolean isServerThread();

    /** Returns the Server thread, which runs all legacy plugin code. */
    Thread serverThread();

    /** Returns the lease held or borrowed by the current thread. */
    Optional<Lease> currentLease();

    /** Returns the phase of the tick in progress. */
    Optional<TickPhase> currentPhase();

    /** Returns how Magnetite runs a plugin's code. */
    PluginMode mode(Plugin plugin);

    /** Tells whether a plugin runs on worker threads. */
    default boolean isParallelSafe(Plugin plugin) {
        return mode(plugin).isParallel();
    }
}
