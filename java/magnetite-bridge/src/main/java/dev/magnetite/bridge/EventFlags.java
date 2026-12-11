package dev.magnetite.bridge;

import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.VarHandle;
import java.util.Objects;

/** One flag byte per event kind, shared with Rust. */
public final class EventFlags {

    /** At least one listener exists. */
    public static final byte HAS_ANY = 1;

    /** At least one listener belongs to a legacy plugin that must run on the Server thread. */
    public static final byte HAS_LEGACY = 2;

    /** A listener may cancel or change the result, so Rust must wait for it. */
    public static final byte NEEDS_RESULT = 4;

    private static final VarHandle FLAG = ValueLayout.JAVA_BYTE.varHandle();

    private final MemorySegment segment;

    /** Wraps a flag array. */
    public EventFlags(MemorySegment segment) {
        this.segment = segment;
    }

    /** Returns the number of event kinds. */
    public long kindCount() {
        return segment.byteSize();
    }

    /** Reads the flags of one event kind with acquire ordering. */
    public byte get(int kind) {
        return (byte) FLAG.getAcquire(segment, offset(kind));
    }

    /** Writes the flags of one event kind with release ordering. Writers are serialized. */
    public synchronized void set(int kind, byte flags) {
        FLAG.setRelease(segment, offset(kind), flags);
    }

    /** Writes the flags of one event kind only when they differ. */
    public synchronized boolean update(int kind, byte flags) {
        if (get(kind) == flags) {
            return false;
        }
        set(kind, flags);
        return true;
    }

    /** Zeroes every flag byte. */
    public synchronized void clear() {
        for (int kind = 0; kind < segment.byteSize(); kind++) {
            set(kind, (byte) 0);
        }
    }

    /** Tells whether an event kind has any listener. */
    public boolean hasAny(int kind) {
        return (get(kind) & HAS_ANY) != 0;
    }

    /** Tells whether an event kind has a listener that must run on the Server thread. */
    public boolean hasLegacy(int kind) {
        return (get(kind) & HAS_LEGACY) != 0;
    }

    /** Tells whether Rust must wait for the event's result. */
    public boolean needsResult(int kind) {
        return (get(kind) & NEEDS_RESULT) != 0;
    }

    private long offset(int kind) {
        return Objects.checkIndex((long) kind, segment.byteSize());
    }
}
