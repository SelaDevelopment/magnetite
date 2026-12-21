package dev.magnetite.bridge.vanilla;

import java.util.ArrayDeque;
import org.jspecify.annotations.Nullable;

/** The frames that packets on their way through a pipeline came from. */
final class KnownFrames {

    private static final int MOST = 4096;
    // How many packets handlers may drop in a row.
    private static final int DEPTH = 64;

    // A packet followed by its frame.
    private final ArrayDeque<Object> known = new ArrayDeque<>();

    /** Notes the frame of a packet. */
    void add(Object packet, byte[] frame) {
        if (known.size() >= MOST * 2) {
            known.poll();
            known.poll();
        }
        known.add(packet);
        known.add(frame);
    }

    /** Returns the frame of a packet and forgets the packets before it. */
    byte @Nullable [] take(Object packet) {
        if (known.peek() != packet) {
            int before = before(packet);
            for (int left = before; left > 0; left--) {
                known.poll();
            }
            if (before < 0) {
                return null;
            }
        }
        known.poll();
        return (byte[]) known.poll();
    }

    // Entries before a packet. Minus one without it.
    private int before(Object packet) {
        int at = 0;
        for (Object entry : known) {
            if (at >= DEPTH * 2) {
                return -1;
            }
            if (entry == packet) {
                return at;
            }
            at++;
        }
        return -1;
    }
}
