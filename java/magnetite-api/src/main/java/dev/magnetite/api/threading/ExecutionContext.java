package dev.magnetite.api.threading;

/** The kind of Magnetite thread the caller is on. */
public enum ExecutionContext {
    /** The Server thread outside P1 and P6. */
    SERVER_THREAD,
    /** A Lattice worker that ticks one tile. No plugin code runs there yet. */
    TILE_WORKER,
    /** The Server thread during P1. */
    GLOBAL_PHASE,
    /** The Server thread during P6. */
    MAIN_WINDOW,
    /** The async pool that runs async tasks and future callbacks. */
    ASYNC,
    /** A network I/O thread. */
    NETWORK,
    /** A thread Magnetite did not create. */
    OTHER;

    /** Tells whether this context runs on the Server thread. */
    public boolean isServerThread() {
        return this == SERVER_THREAD || this == GLOBAL_PHASE || this == MAIN_WINDOW;
    }
}
