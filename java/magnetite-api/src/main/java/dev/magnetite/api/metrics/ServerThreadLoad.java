package dev.magnetite.api.metrics;

/** Milliseconds per tick of work on the Server thread. The budget is about 35 ms. */
public record ServerThreadLoad(
        MetricsWindow window,
        double busyMillis,
        double eventMillis,
        double taskMillis,
        double handoffsPerTick,
        double meanHandoffMicros) {
}
