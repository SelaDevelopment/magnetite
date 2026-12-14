package dev.magnetite.api.metrics;

/** Load on the Server thread over a window. The budget is about 35 ms. */
public record ServerThreadLoad(
        MetricsWindow window,
        double busyMillis,
        double eventMillis,
        double taskMillis,
        double handoffsPerTick,
        double meanHandoffMicros) {
}
