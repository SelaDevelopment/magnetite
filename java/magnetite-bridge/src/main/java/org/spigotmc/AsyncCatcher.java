// Magnetite class under the Spigot name plugins look up. Not Spigot or Paper code.
package org.spigotmc;

import dev.magnetite.bridge.ServerThread;

/** Refuses work that needs the Server thread on any other thread. */
public final class AsyncCatcher {

    private AsyncCatcher() {
    }

    /** Fails when the caller is not the Server thread. */
    public static void catchOp(String reason) {
        if (!ServerThread.isCurrent()) {
            throw new IllegalStateException("Only the Server thread may do this, " + reason);
        }
    }
}
