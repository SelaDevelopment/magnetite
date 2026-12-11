package dev.magnetite.api.threading;

/** The kind of Magnetite thread the caller is on. */
public enum ExecutionContext {
    /** The Server thread outside P6, such as when dispatching a tile's event on a lent lease. */
    SERVER_THREAD,
    /** A Lattice worker ticking one tile in P2 to P4 under its lease. */
    TILE_WORKER,
    /** The serial P1 Global phase. */
    GLOBAL_PHASE,
    /** The Server thread during P6, with the whole world paused. */
    MAIN_WINDOW,
    /** The async pool that runs async tasks and future callbacks. */
    ASYNC,
    /** A network I/O thread, where packet listeners run. */
    NETWORK,
    /** A thread Magnetite did not create, such as one a plugin started. */
    OTHER;

    /** Tells whether this context runs on the Server thread. */
    public boolean isServerThread() {
        return this == SERVER_THREAD || this == MAIN_WINDOW;
    }
}
