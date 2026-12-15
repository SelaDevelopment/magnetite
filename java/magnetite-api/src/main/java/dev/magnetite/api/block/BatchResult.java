package dev.magnetite.api.block;

/** Outcome of an applied block batch. */
public record BatchResult(
        long firstTick, int ticks, long requested, long changed, long skippedUnloaded, long applyNanos) {

    /** Returns writes that left the block unchanged. */
    public long unchanged() {
        return requested - changed - skippedUnloaded;
    }
}
