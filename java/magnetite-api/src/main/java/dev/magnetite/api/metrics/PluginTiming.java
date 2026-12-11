package dev.magnetite.api.metrics;

/** Time one plugin cost over a window, as means per tick. */
public record PluginTiming(
        String plugin,
        MetricsWindow window,
        double serverThreadMillis,
        double eventMillis,
        double taskMillis,
        double workerMillis,
        long eventCalls,
        long taskRuns) {
}
