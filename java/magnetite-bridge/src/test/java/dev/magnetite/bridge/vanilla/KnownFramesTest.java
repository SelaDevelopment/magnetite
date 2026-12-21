package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;

import org.junit.jupiter.api.Test;

/** Finds the frames of packets that plugins drop or add. */
class KnownFramesTest {

    @Test
    void droppedAndForeignPacketsDoNotHideTheNextOnes() {
        KnownFrames known = new KnownFrames();
        Object[] packets = new Object[300];
        byte[][] frames = new byte[packets.length][1];
        for (int i = 0; i < packets.length; i++) {
            packets[i] = new Object();
            known.add(packets[i], frames[i]);
        }
        assertSame(frames[0], known.take(packets[0]));
        assertNull(known.take(new Object()));
        assertSame(frames[1], known.take(packets[1]));
        assertSame(frames[20], known.take(packets[20]));
        assertNull(known.take(packets[5]));
        assertSame(frames[21], known.take(packets[21]));
    }

    @Test
    void oldPacketsMakeRoom() {
        KnownFrames known = new KnownFrames();
        Object first = new Object();
        known.add(first, new byte[1]);
        Object last = first;
        for (int i = 0; i < 5000; i++) {
            last = new Object();
            known.add(last, new byte[1]);
        }
        assertNull(known.take(first));
        assertNull(known.take(last));
    }
}
