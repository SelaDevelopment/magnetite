package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_LONG;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import org.junit.jupiter.api.Test;

/** Checks the per thread downcall buffer and compares it with a confined arena per call. */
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

    // A real downcall with a buffer argument, so only the buffer strategy differs.
    @Test
    @SuppressWarnings("restricted")
    void benchmarkAgainstConfinedArena() throws Throwable {
        Linker linker = Linker.nativeLinker();
        MethodHandle strnlen = linker.downcallHandle(linker.defaultLookup().find("strnlen").orElseThrow(),
                FunctionDescriptor.of(JAVA_LONG, ADDRESS, JAVA_LONG));
        int calls = 2_000_000;
        long sink = 0;
        for (int round = 0; round < 3; round++) {
            long arena = System.nanoTime();
            for (int i = 0; i < calls; i++) {
                try (Arena a = Arena.ofConfined()) {
                    MemorySegment in = a.allocateFrom(JAVA_BYTE, TEXT);
                    a.allocate(4096);
                    sink += (long) strnlen.invokeExact(in, (long) TEXT.length);
                }
            }
            arena = System.nanoTime() - arena;
            long scratch = System.nanoTime();
            for (int i = 0; i < calls; i++) {
                try (Scratch s = Scratch.open()) {
                    MemorySegment in = s.allocateFrom(JAVA_BYTE, TEXT);
                    s.allocate(4096);
                    sink += (long) strnlen.invokeExact(in, (long) TEXT.length);
                }
            }
            scratch = System.nanoTime() - scratch;
            System.out.println(String.format(Locale.ROOT, "downcall buffer round %d, confined arena %.1f ns, scratch %.1f ns",
                    round, arena / (double) calls, scratch / (double) calls));
            if (round == 2) {
                assertTrue(scratch < arena, "the scratch buffer is faster than an arena per call");
            }
        }
        assertEquals(6L * calls * TEXT.length, sink);
    }
}
