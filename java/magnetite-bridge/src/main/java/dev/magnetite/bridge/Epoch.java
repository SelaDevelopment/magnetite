package dev.magnetite.bridge;

import java.util.concurrent.atomic.AtomicLong;

/** Counts the moments when values read from Rust may have changed. */
public final class Epoch {

    private static final AtomicLong NOW = new AtomicLong();
    private static final ThreadLocal<Long> EVENT = ThreadLocal.withInitial(() -> 0L);

    private Epoch() {
    }

    /** The current count. Values read under an older count are stale. */
    public static long now() {
        return NOW.get();
    }

    /** The event that runs on this thread. Zero outside events. */
    public static long event() {
        return EVENT.get();
    }

    /** Starts an event and returns the one around it. */
    static long enter() {
        long outer = EVENT.get();
        EVENT.set(NOW.incrementAndGet());
        return outer;
    }

    /** Goes back to the event around the one that ended. */
    static void leave(long outer) {
        EVENT.set(outer);
        advance();
    }

    /** Makes every value read so far stale. */
    public static void advance() {
        NOW.incrementAndGet();
    }
}
