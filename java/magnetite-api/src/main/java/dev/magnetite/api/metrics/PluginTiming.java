package dev.magnetite.api.metrics;

/** Milliseconds per tick one plugin cost. The worker time is what it ran off the Server thread. */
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
