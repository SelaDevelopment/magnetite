package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;

import java.lang.foreign.MemorySegment;
import java.nio.charset.StandardCharsets;
import org.junit.jupiter.api.Test;

/** Checks the per thread downcall buffer. */
class ScratchTest {

    private static final byte[] TEXT = "a typical chat line or json component of some length".getBytes(StandardCharsets.UTF_8);

    @Test
    void framesNestAndSpill() {
        try (Scratch outer = Scratch.open()) {
            MemorySegment a = outer.allocateFrom(JAVA_BYTE, TEXT);
            long before;
            try (Scratch inner = Scratch.open()) {
                MemorySegment b = inner.allocate(64);
                assertNotEquals(a.address(), b.address(), "an inner frame does not reuse live memory");
                MemorySegment big = inner.allocate(Scratch.SIZE * 2L);
                assertEquals(Scratch.SIZE * 2L, big.byteSize(), "large requests spill to an arena");
                before = b.address();
            }
            try (Scratch again = Scratch.open()) {
                assertEquals(before, again.allocate(64).address(), "a closed frame gives its memory back");
            }
            assertEquals(TEXT.length, a.byteSize());
            assertEquals(TEXT[3], a.get(JAVA_BYTE, 3), "outer data survives inner frames");
        }
    }
}
