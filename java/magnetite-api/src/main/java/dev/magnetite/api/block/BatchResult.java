package dev.magnetite.api.block;

/** Outcome of an applied block batch. Unloaded chunks are never loaded and count as skipped. */
public record BatchResult(
        long firstTick, int ticks, long requested, long changed, long skippedUnloaded, long applyNanos) {

    /** Returns writes that changed nothing or were replaced by a later write of the batch. */
    public long unchanged() {
        return requested - changed - skippedUnloaded;
    }
}
