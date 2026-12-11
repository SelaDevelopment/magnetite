package dev.magnetite.bridge;

import dev.magnetite.bridge.net.PacketLayer;
import dev.magnetite.bridge.net.PlayerChannels;
import java.util.logging.Level;
import java.util.logging.Logger;

/** Whether plugins get Minecraft classes. */
public final class VanillaMode {

    /** The message for plugins that ask for Minecraft objects without them. */
    public static final String ABSENT = "Minecraft classes are not on the class path. Set eula=true in eula.txt "
            + "and restart, then Magnetite downloads Mojang's server jar for plugins that use them.";

    private static volatile boolean ready;

    private VanillaMode() {
    }

    /** Starts the Minecraft classes when Rust put them on the class path. */
    public static void start(Logger logger) {
        if (!Boolean.getBoolean("magnetite.vanilla")) {
            return;
        }
        long started = System.nanoTime();
        try {
            Class<?> runtime = Class.forName("dev.magnetite.bridge.vanilla.VanillaRuntime");
            PlayerChannels.useLayer((PacketLayer) runtime.getMethod("start").invoke(null));
            ready = true;
            logger.info(String.format("Started the Minecraft classes for plugins in %d ms",
                    (System.nanoTime() - started) / 1_000_000));
        } catch (ReflectiveOperationException | LinkageError | RuntimeException e) {
            logger.log(Level.SEVERE, "Could not start the Minecraft classes, plugins that use them will fail", e);
        }
    }

    /** Tells whether the Minecraft classes started. */
    public static boolean ready() {
        return ready;
    }
}
