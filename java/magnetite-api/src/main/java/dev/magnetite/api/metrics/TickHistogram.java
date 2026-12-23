package dev.magnetite.api.metrics;

import java.util.List;

/** Distribution of whole-tick durations over one window. Immutable. */
public interface TickHistogram {

    /** One histogram bucket with an inclusive upper bound. The bucket before it ends at half the bound. */
    record Bucket(double upperBoundMillis, long count) {
    }

    /** Returns the window this histogram was sampled over. */
    MetricsWindow window();

    /** Returns the number of ticks sampled. */
    long sampleCount();

    /** Returns the mean tick duration in milliseconds. */
    double meanMillis();

    /** Returns the shortest tick in milliseconds. */
    double minMillis();

    /** Returns the longest tick in milliseconds. */
    double maxMillis();

    /** Returns a percentile from 0 to 100 in milliseconds. */
    double percentileMillis(double percentile);

    /** Returns the buckets on a log scale from the shortest to the longest tick. */
    List<Bucket> buckets();
}
