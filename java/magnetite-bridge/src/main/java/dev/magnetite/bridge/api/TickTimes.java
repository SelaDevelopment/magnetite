package dev.magnetite.bridge.api;

import dev.magnetite.api.metrics.MetricsWindow;
import dev.magnetite.api.metrics.TickHistogram;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** The durations of the ticks of one window. */
final class TickTimes implements TickHistogram {

    // The upper bound of the first bucket in milliseconds.
    private static final double FIRST_BOUND = 0.25;

    private final MetricsWindow window;
    private final float[] sorted;
    private final double mean;

    TickTimes(MetricsWindow window, float[] millis) {
        this.window = window;
        this.sorted = millis.clone();
        Arrays.sort(sorted);
        double sum = 0;
        for (float ms : sorted) {
            sum += ms;
        }
        this.mean = sorted.length == 0 ? 0 : sum / sorted.length;
    }

    @Override
    public MetricsWindow window() {
        return window;
    }

    @Override
    public long sampleCount() {
        return sorted.length;
    }

    @Override
    public double meanMillis() {
        return mean;
    }

    @Override
    public double minMillis() {
        return percentileMillis(0);
    }

    @Override
    public double maxMillis() {
        return percentileMillis(100);
    }

    @Override
    public double percentileMillis(double percentile) {
        if (!(percentile >= 0 && percentile <= 100)) {
            throw new IllegalArgumentException("A percentile lies between 0 and 100, not at " + percentile);
        }
        if (sorted.length == 0) {
            return 0;
        }
        int rank = (int) Math.ceil(percentile / 100 * sorted.length);
        return sorted[Math.max(rank, 1) - 1];
    }

    @Override
    public List<Bucket> buckets() {
        List<Bucket> out = new ArrayList<>();
        double bound = FIRST_BOUND;
        for (int from = 0; from < sorted.length; bound *= 2) {
            int to = from;
            while (to < sorted.length && sorted[to] <= bound) {
                to++;
            }
            if (to > from || !out.isEmpty()) {
                out.add(new Bucket(bound, to - from));
            }
            from = to;
        }
        return List.copyOf(out);
    }
}
