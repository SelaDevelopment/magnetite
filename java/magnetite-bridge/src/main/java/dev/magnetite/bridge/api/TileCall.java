package dev.magnetite.bridge.api;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;

/** The host call of the tile and threading services. */
final class TileCall {

    /** The number of the call. */
    static final int CALL = 174;

    /** Reads the running phase and what the calling thread may touch. */
    static final int HERE = 0;
    /** Asks for one run of the tile tasks. */
    static final int RUN = 1;
    /** Reads what one tile holds. */
    static final int HELD = 2;
    /** Lists the tiles of a world that ticked last. */
    static final int ACTIVE = 3;
    /** Copies what every tile holds for other threads. */
    static final int COPY = 4;
    /** Reads the mean time of one tile. */
    static final int TIME = 5;

    private TileCall() {
    }

    static HostCall.Result ask(int what, int world, int... more) {
        Wire.Writer out = new Wire.Writer().i32(what);
        for (int value : more) {
            out.i32(value);
        }
        return HostCall.ask(CALL, world, out.toBytes());
    }
}
