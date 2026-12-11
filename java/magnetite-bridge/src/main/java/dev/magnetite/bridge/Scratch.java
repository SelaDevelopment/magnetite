package dev.magnetite.bridge;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SegmentAllocator;
import org.jspecify.annotations.Nullable;

/** A per thread native buffer that downcalls borrow in place of a confined arena per call. */
public final class Scratch implements SegmentAllocator, AutoCloseable {

    /** Bytes kept per thread. */
    static final int SIZE = 16 * 1024;
    private static final int MAX_DEPTH = 32;
    private static final ThreadLocal<Scratch> LOCAL = ThreadLocal.withInitial(Scratch::new);

    private final MemorySegment memory = Arena.ofAuto().allocate(SIZE, 16);
    private final long[] marks = new long[MAX_DEPTH];
    private final @Nullable Arena[] spills = new Arena[MAX_DEPTH];
    private int depth;
    private long offset;

    private Scratch() {
    }

    /** Opens a frame on the calling thread's buffer. */
    public static Scratch open() {
        Scratch s = LOCAL.get();
        if (s.depth == MAX_DEPTH) {
            throw new IllegalStateException("Downcall buffers nested too deep");
        }
        s.marks[s.depth++] = s.offset;
        return s;
    }

    @Override
    public MemorySegment allocate(long byteSize, long byteAlignment) {
        if (depth == 0) {
            throw new IllegalStateException("Scratch buffer used outside an open frame");
        }
        long start = (offset + byteAlignment - 1) & -byteAlignment;
        if (byteSize <= SIZE && start <= SIZE - byteSize) {
            offset = start + byteSize;
            return memory.asSlice(start, byteSize);
        }
        Arena spill = spills[depth - 1];
        if (spill == null) {
            spill = Arena.ofConfined();
            spills[depth - 1] = spill;
        }
        return spill.allocate(byteSize, byteAlignment);
    }

    @Override
    public void close() {
        depth--;
        offset = marks[depth];
        Arena spill = spills[depth];
        if (spill != null) {
            spills[depth] = null;
            spill.close();
        }
    }
}
