package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.server.ServerExceptionEvent;
import com.destroystokyo.paper.exception.ServerException;
import org.bukkit.Bukkit;

/** Tells listeners about exceptions the server caught. */
public final class Faults {

    private static final ThreadLocal<Boolean> REPORTING = ThreadLocal.withInitial(() -> false);

    private Faults() {
    }

    /** Calls the exception event. An exception inside its listeners is only logged. */
    public static void report(ServerException exception) {
        if (ServerExceptionEvent.getHandlerList().getRegisteredListeners().length == 0 || REPORTING.get()
                || !(Bukkit.getServer() instanceof MagnetiteServer server)) {
            return;
        }
        REPORTING.set(true);
        try {
            server.plugins().callEventAnyThread(new ServerExceptionEvent(exception));
        } finally {
            REPORTING.remove();
        }
    }
}
