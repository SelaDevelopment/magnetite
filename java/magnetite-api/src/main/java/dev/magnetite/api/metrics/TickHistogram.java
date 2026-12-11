package dev.magnetite.api.metrics;

import java.util.List;

/** Distribution of whole-tick durations over one window. Immutable. */
public interface TickHistogram {

    /** One histogram bucket with an inclusive upper bound, the last bucket is unbounded. */
    record Bucket(double upperBoundMillis, long count) {
    }

    /** Returns the window this histogram was sampled over. */
    MetricsWindow window();

    /** Returns the number of ticks sampled, at most the window length. */
    long sampleCount();

    /** Returns the mean tick duration in milliseconds. */
    double meanMillis();

    /** Returns the shortest tick in milliseconds. */
    double minMillis();

    /** Returns the longest tick in milliseconds. */
    double maxMillis();

    /** Returns a percentile from 0 to 100 in milliseconds, throws when out of range. */
    double percentileMillis(double percentile);

    /** Returns the buckets on a log scale, in ascending bound order. */
    List<Bucket> buckets();
}
