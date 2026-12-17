package dev.magnetite.bridge.bootstrap;

import io.papermc.paper.datapack.DatapackManager;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause;
import java.util.logging.Level;
import java.util.logging.Logger;

/** The events plugins can only hear in their bootstrapper. */
public final class BootstrapEvents {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    private static boolean started;

    private BootstrapEvents() {
    }

    /** Runs after every bootstrapper. The registries take entries only the first time. */
    public static void afterBootstrap(DatapackManager manager) {
        Cause cause = started ? Cause.RELOAD : Cause.INITIAL;
        started = true;
        step(() -> PackDiscovery.run(manager, cause));
        step(RegistryRound::runAll);
        step(BootstrapHost::load);
        step(() -> TagRound.runAll(cause));
    }

    // A step that fails never stops the server.
    private static void step(Runnable step) {
        try {
            step.run();
        } catch (RuntimeException e) {
            LOGGER.log(Level.SEVERE, "Could not finish the events of the bootstrappers", e);
        }
    }

    /** Runs before the data packs load again. */
    public static void beforeReload(DatapackManager manager) {
        step(() -> PackDiscovery.run(manager, Cause.RELOAD));
    }

    /** Runs after the data packs loaded again. */
    public static void afterReload() {
        step(() -> TagRound.runAll(Cause.RELOAD));
    }
}
