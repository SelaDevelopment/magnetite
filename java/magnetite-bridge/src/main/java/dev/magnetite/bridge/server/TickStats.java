package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Native;

/** Tick rate and tick times for getTPS, with the rate taken from up_run_tasks spacing. */
final class TickStats {

    private static final int[] WINDOWS = {1200, 6000, 18000};
    private static final int SAMPLES = 100;
    // One minute of full tick times for the mspt command.
    private static final int HISTORY = 1200;

    private final double[] averages = {20, 20, 20};
    private final long[] durations = new long[SAMPLES];
    private final long[] history = new long[HISTORY];
    private long ticks;
    private long lastStart;

    /** Records one tick from the nano times the Java share started and ended. */
    synchronized void record(long start, long end) {
        if (lastStart != 0) {
            long interval = Math.max(1, start - lastStart);
            double sample = Math.min(20.0, 1_000_000_000.0 / interval);
            for (int i = 0; i < WINDOWS.length; i++) {
                long n = Math.min(ticks, WINDOWS[i]);
                averages[i] += (sample - averages[i]) / Math.max(1, n);
            }
        }
        lastStart = start;
        durations[(int) (ticks % SAMPLES)] = end - start;
        // The newest Rust tick time is the one before this Java share, or this share on an old table.
        long[] rust = Native.tickTimes();
        history[(int) (ticks % HISTORY)] = rust.length > 0 ? rust[0] : end - start;
        ticks++;
    }

    /** Returns the full tick times of the last ticks, with ticks not run yet counting as zero. */
    synchronized long[] lastTicks(int count) {
        int n = Math.min(count, HISTORY);
        long[] out = new long[n];
        for (int i = 0; i < n; i++) {
            long tick = ticks - 1 - i;
            out[i] = tick < 0 ? 0 : history[(int) (tick % HISTORY)];
        }
        return out;
    }

    /** Returns the average tick rate over one, five and fifteen minutes. */
    synchronized double[] tps() {
        return averages.clone();
    }

    /** Returns the last hundred tick times in nanoseconds. */
    synchronized long[] tickTimes() {
        long[] rust = Native.tickTimes();
        return rust.length > 0 ? rust : durations.clone();
    }

    /** Returns the average tick time in milliseconds. */
    synchronized double averageMillis() {
        long[] rust = Native.tickTimes();
        if (rust.length > 0) {
            long sum = 0;
            for (long time : rust) {
                sum += time;
            }
            return sum / (double) rust.length / 1_000_000.0;
        }
        long count = Math.min(ticks, SAMPLES);
        if (count == 0) {
            return 0;
        }
        long sum = 0;
        for (int i = 0; i < count; i++) {
            sum += durations[i];
        }
        return sum / (double) count / 1_000_000.0;
    }
}
