package dev.magnetite.bridge;

import dev.magnetite.bridge.net.PacketLayer;
import dev.magnetite.bridge.net.PlayerChannels;
import java.io.File;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.List;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Whether plugins get Minecraft classes. */
public final class VanillaMode {

    /** The message for plugins that ask for Minecraft objects without them. */
    public static final String ABSENT = "Minecraft classes are not on the class path. Set eula=true in eula.txt "
            + "and restart, then Magnetite downloads Mojang's server jar for plugins that use them.";

    private static volatile boolean ready;

    private VanillaMode() {
    }

    /** Starts the Minecraft classes for the plugin jars of some folders, when Rust put them on the class path. */
    public static void start(Logger logger, @Nullable File... folders) {
        if (!Boolean.getBoolean("magnetite.vanilla")) {
            return;
        }
        long started = System.nanoTime();
        List<File> jars = new ArrayList<>();
        for (File folder : folders) {
            File[] found = folder == null ? null : folder.listFiles((dir, name) -> name.endsWith(".jar"));
            if (found != null) {
                Collections.addAll(jars, found);
            }
        }
        try {
            Class<?> runtime = Class.forName("dev.magnetite.bridge.vanilla.VanillaRuntime");
            PlayerChannels.useLayer((PacketLayer) runtime.getMethod("start", Collection.class).invoke(null, jars));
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
