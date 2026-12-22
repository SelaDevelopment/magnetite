package io.papermc.paper.util;

import dev.magnetite.bridge.ServerThread;
import java.util.concurrent.Executor;

/** Ways to the Server thread. */
public final class MCUtil {

    /** Runs tasks on the Server thread. */
    public static final Executor MAIN_EXECUTOR = ServerThread::execute;

    private MCUtil() {
    }
}
