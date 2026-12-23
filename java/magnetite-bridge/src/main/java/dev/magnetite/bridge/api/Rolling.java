package dev.magnetite.bridge.api;

import dev.magnetite.api.metrics.MetricsWindow;

/** Sums of the last ticks for every window. A window moves on in ten steps. */
final class Rolling {

    private static final int STEPS = 10;
    private static final MetricsWindow[] WINDOWS = MetricsWindow.values();

    private final int fields;
    // The sums of every window by step and field.
    private final long[][] sums = new long[WINDOWS.length][];
    // The step each slot holds.
    private final long[][] steps = new long[WINDOWS.length][STEPS];

    Rolling(int fields) {
        this.fields = fields;
        for (int i = 0; i < WINDOWS.length; i++) {
            sums[i] = new long[STEPS * fields];
        }
    }

    /** Adds the values of one tick. */
    void add(long tick, long[] values) {
        for (int i = 0; i < WINDOWS.length; i++) {
            long step = tick / (WINDOWS[i].ticks() / STEPS);
            int slot = (int) (step % STEPS);
            boolean fresh = steps[i][slot] != step;
            steps[i][slot] = step;
            for (int f = 0; f < fields; f++) {
                int at = slot * fields + f;
                sums[i][at] = values[f] + (fresh ? 0 : sums[i][at]);
            }
        }
    }

    /** Returns the sums of the window that ends with a tick. */
    long[] sum(MetricsWindow window, long tick) {
        int i = window.ordinal();
        long now = tick / (window.ticks() / STEPS);
        long[] out = new long[fields];
        for (int slot = 0; slot < STEPS; slot++) {
            if (steps[i][slot] + STEPS > now) {
                for (int f = 0; f < fields; f++) {
                    out[f] += sums[i][slot * fields + f];
                }
            }
        }
        return out;
    }
}
