package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.bukkit.Color;
import org.bukkit.block.BlockFace;
import org.bukkit.block.BlockSupport;

/** Facts of every block state that the host knows. */
final class StateFacts {

    private static final int STATES = 19;
    private static final int OCCLUDES = 1 << 18;
    private static final int RANDOM_TICKS = 1 << 19;
    private static final int COLORS = 64;

    private static volatile StateFacts loaded = new StateFacts(new int[COLORS], new int[0]);

    private final int[] colors;
    private final int[] bits;

    private StateFacts(int[] colors, int[] bits) {
        this.colors = colors;
        this.bits = bits;
    }

    private static StateFacts get() {
        StateFacts known = loaded;
        if (known.bits.length > 0) {
            return known;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, new Wire.Writer().i32(STATES).toBytes());
        if (!r.ok()) {
            return known;
        }
        Wire.Reader in = r.reader();
        int[] colors = new int[COLORS];
        for (int i = 0; i < COLORS; i++) {
            colors[i] = in.i32();
        }
        int[] bits = new int[in.i32()];
        for (int i = 0; i < bits.length; i++) {
            bits[i] = in.i32();
        }
        known = new StateFacts(colors, bits);
        loaded = known;
        return known;
    }

    private static int bits(int state) {
        int[] all = get().bits;
        return state >= 0 && state < all.length ? all[state] : 0;
    }

    /** Tells whether a face of a state holds a kind of block. */
    static boolean sturdy(int state, BlockFace face, BlockSupport support) {
        int side = LevelCalls.face(face);
        if (side < 0 || side > 5) {
            throw new IllegalArgumentException("Support needs one of the six block faces, not " + face);
        }
        int part = switch (support) {
            case FULL -> 0;
            case CENTER -> 1;
            case RIGID -> 2;
        };
        return (bits(state) & 1 << side * 3 + part) != 0;
    }

    /** Tells whether a state can hide the faces of its neighbours. */
    static boolean occludes(int state) {
        return (bits(state) & OCCLUDES) != 0;
    }

    /** Tells whether random ticks reach a state. */
    static boolean randomlyTicks(int state) {
        return (bits(state) & RANDOM_TICKS) != 0;
    }

    /** Reads the light a state gives off. */
    static int light(int state) {
        return bits(state) >> 20 & 15;
    }

    /** Reads the color of a state on maps. */
    static Color mapColor(int state) {
        return Color.fromRGB(get().colors[bits(state) >>> 24] & 0xFFFFFF);
    }
}
