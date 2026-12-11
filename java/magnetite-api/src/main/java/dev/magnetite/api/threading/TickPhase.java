package dev.magnetite.api.threading;

/** The eight phases of one Lattice tick, in execution order. */
public enum TickPhase {
    /** P0 promotes loaded chunks, rebuilds the active-tile set and drains network input. */
    INGEST(false),
    /** P1 runs time, weather, border, raids and global region scheduler tasks. */
    GLOBAL(false),
    /** P2 runs player movement, digging, placing and commands, in four colors. */
    PLAYERS(true),
    /** P3 runs block, fluid and random ticks, spawning and region scheduler tasks, in four colors. */
    WORLD(true),
    /** P4 runs entities, block entities and entity scheduler tasks, in four colors. */
    ENTITIES(true),
    /** P5 applies deferred cross-tile writes, migrations, escaped operations and block batches. */
    COMMIT(false),
    /** P6 is the main window on the Server thread, where legacy sync tasks run. */
    MAIN_WINDOW(false),
    /** P7 is the parallel read-only publish of tracking, packets and snapshot captures. */
    PUBLISH(false);

    private final boolean colored;

    TickPhase(boolean colored) {
        this.colored = colored;
    }

    /** Returns the phase index, 0 for P0 up to 7 for P7. */
    public int index() {
        return ordinal();
    }

    /** Returns the short label, such as P3. */
    public String label() {
        return "P" + ordinal();
    }

    /** Tells whether this phase runs as four checkerboard color sub-steps on tile workers. */
    public boolean isColored() {
        return colored;
    }
}
