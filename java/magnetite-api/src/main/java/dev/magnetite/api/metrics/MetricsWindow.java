package dev.magnetite.api.metrics;

/** Rolling sample windows, counted in ticks. A lagging server covers more wall time. */
public enum MetricsWindow {
    /** Last 100 ticks. */
    SECONDS_5(100),
    /** Last 200 ticks. */
    SECONDS_10(200),
    /** Last 1,200 ticks. */
    MINUTE_1(1_200),
    /** Last 6,000 ticks. */
    MINUTES_5(6_000),
    /** Last 18,000 ticks. */
    MINUTES_15(18_000);

    private final int ticks;

    MetricsWindow(int ticks) {
        this.ticks = ticks;
    }

    /** Returns the window length in ticks. */
    public int ticks() {
        return ticks;
    }
}
