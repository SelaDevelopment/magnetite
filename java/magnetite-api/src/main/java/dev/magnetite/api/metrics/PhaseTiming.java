package dev.magnetite.api.metrics;

import dev.magnetite.api.threading.TickPhase;

/** Timing of one tick phase over a window. Colored phases include all four color sub steps. */
public record PhaseTiming(
        TickPhase phase, MetricsWindow window, double meanMillis, double maxMillis, double workerMillis) {

    /** Returns the effective parallelism. */
    public double parallelism() {
        return meanMillis == 0 ? 0 : workerMillis / meanMillis;
    }
}
