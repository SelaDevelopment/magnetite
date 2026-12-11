package dev.magnetite.api.block;

/** Outcome of an applied block batch, with tick spread, counts and native apply time. */
public record BatchResult(
        long firstTick, int ticks, long requested, long changed, long skippedUnloaded, long applyNanos) {

    /** Returns writes that left the block unchanged, requested minus changed minus skipped. */
    public long unchanged() {
        return requested - changed - skippedUnloaded;
    }
}
