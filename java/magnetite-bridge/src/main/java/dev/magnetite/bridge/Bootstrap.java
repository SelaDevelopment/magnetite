package dev.magnetite.bridge;

import dev.magnetite.bridge.logging.NativeLogHandler;
import dev.magnetite.bridge.server.MagnetiteServer;
import java.io.File;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** The single JNI entry point. */
public final class Bootstrap {

    private static @Nullable NativeTable table;

    private Bootstrap() {
    }

    /** Binds the native table, adopts the calling thread as the Server thread and starts Bukkit. */
    public static synchronized void init(long fnTableAddress, int abiVersion) {
        if (abiVersion < NativeTable.MIN_ABI_VERSION || abiVersion > NativeTable.ABI_VERSION) {
            throw new IllegalStateException(
                    "ABI mismatch, native " + abiVersion + ", bridge " + NativeTable.MIN_ABI_VERSION + " to "
                            + NativeTable.ABI_VERSION);
        }
        if (fnTableAddress == 0) {
            throw new IllegalArgumentException("Function table address is zero");
        }
        if (table != null) {
            throw new IllegalStateException("Bootstrap.init already ran");
        }
        NativeTable bound = NativeTable.bind(fnTableAddress);
        ServerThread.adopt(Thread.currentThread());
        // Paper service lookups use the context class loader.
        Thread.currentThread().setContextClassLoader(Bootstrap.class.getClassLoader());
        NativeTable.install(bound);
        NativeLogHandler.install();
        try {
            File plugins = new File(System.getProperty(MagnetiteServer.PLUGINS_PROPERTY, "plugins"));
            MagnetiteServer server = MagnetiteServer.start(bound.eventFlags(), plugins);
            Upcalls.install(server.dispatcher());
            bound.installUpcalls();
        } catch (RuntimeException | Error e) {
            Logger.getLogger("Magnetite").log(Level.SEVERE, "Bridge init failed", e);
            throw e;
        }
        table = bound;
    }

    /** Tells whether init completed. */
    public static synchronized boolean isInitialized() {
        return table != null;
    }
}
