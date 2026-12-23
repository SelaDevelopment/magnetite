package dev.magnetite.api.metrics;

import dev.magnetite.api.threading.TickPhase;

/** Milliseconds per tick of one phase in all worlds. The worker time is work summed over all threads. */
public record PhaseTiming(
        TickPhase phase, MetricsWindow window, double meanMillis, double maxMillis, double workerMillis) {

    /** Returns the effective parallelism. */
    public double parallelism() {
        return meanMillis == 0 ? 0 : workerMillis / meanMillis;
    }
}
