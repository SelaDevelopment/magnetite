package dev.magnetite.bridge.api;

import dev.magnetite.api.threading.TickPhase;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** What Rust knows about the calling thread with a negative world when it may touch none. */
record Here(@Nullable TickPhase phase, boolean network, int world, @Nullable TilePos tile) {

    private static final TickPhase[] PHASES = TickPhase.values();
    private static final Here NOWHERE = new Here(null, false, -1, null);

    static Here now() {
        HostCall.Result r = TileCall.ask(TileCall.HERE, 0);
        if (!r.ok()) {
            return NOWHERE;
        }
        Wire.Reader in = r.reader();
        int phase = in.i32();
        boolean network = in.i32() != 0;
        int world = in.hasMore() ? in.i32() : -1;
        TilePos tile = in.hasMore() ? new TilePos(in.i32(), in.i32()) : null;
        return new Here(phase < 0 ? null : PHASES[phase], network, world, tile);
    }
}
