package dev.magnetite.bridge.api;

import dev.magnetite.api.metrics.MetricsWindow;
import dev.magnetite.api.metrics.PluginTiming;
import dev.magnetite.bridge.ServerThread;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.LongAdder;
import org.jspecify.annotations.Nullable;

/** Times the code of plugins while somebody asks for it. */
public final class PluginCosts {

    /** Code a plugin runs. */
    public enum Kind {
        /** An event listener. */
        EVENT,
        /** A scheduled task. */
        TASK,
        /** A command or a packet listener. */
        OTHER
    }

    /** Code of a plugin that runs right now. */
    public static final class Span {
        private final Account account;
        private final Kind kind;
        private final @Nullable Span outer;
        private long own;
        private long resumed;

        private Span(Account account, Kind kind, @Nullable Span outer, long now) {
            this.account = account;
            this.kind = kind;
            this.outer = outer;
            this.resumed = now;
        }
    }

    // What one plugin cost in the current tick and before.
    private static final class Account {
        private final LongAdder events = new LongAdder();
        private final LongAdder tasks = new LongAdder();
        private final LongAdder other = new LongAdder();
        private final LongAdder workers = new LongAdder();
        private final LongAdder calls = new LongAdder();
        private final LongAdder runs = new LongAdder();
        private final Rolling past = new Rolling(FIELDS);

        private long[] take() {
            return new long[] {events.sumThenReset(), tasks.sumThenReset(), other.sumThenReset(),
                workers.sumThenReset(), calls.sumThenReset(), runs.sumThenReset()};
        }
    }

    private static final int FIELDS = 6;
    // Measuring stops when nobody asked for this many ticks.
    private static final int PATIENCE = MetricsWindow.MINUTES_15.ticks();
    private static final double NANOS = 1_000_000.0;

    private static final ThreadLocal<@Nullable Span> CURRENT = new ThreadLocal<>();
    private static final Object LOCK = new Object();
    private static final Map<String, Account> ACCOUNTS = new ConcurrentHashMap<>();
    private static Rolling measured = new Rolling(1);
    private static long tick;
    private static long asked;
    private static volatile boolean on;

    private PluginCosts() {
    }

    /** Starts to time code of a plugin. Returns null while nobody asks. */
    public static @Nullable Span begin(String plugin, Kind kind) {
        if (!on) {
            return null;
        }
        Account account = ACCOUNTS.computeIfAbsent(plugin, k -> new Account());
        long now = System.nanoTime();
        Span outer = CURRENT.get();
        if (outer != null) {
            outer.own += now - outer.resumed;
        }
        Span span = new Span(account, kind, outer, now);
        CURRENT.set(span);
        return span;
    }

    /** Ends what begin returned. */
    public static void end(@Nullable Span span) {
        if (span == null) {
            return;
        }
        long now = System.nanoTime();
        long nanos = span.own + now - span.resumed;
        Account account = span.account;
        if (!ServerThread.isCurrent()) {
            account.workers.add(nanos);
        } else if (span.kind == Kind.EVENT) {
            account.events.add(nanos);
        } else if (span.kind == Kind.TASK) {
            account.tasks.add(nanos);
        } else {
            account.other.add(nanos);
        }
        if (span.kind == Kind.EVENT) {
            account.calls.increment();
        } else if (span.kind == Kind.TASK) {
            account.runs.increment();
        }
        Span outer = span.outer;
        if (outer == null) {
            CURRENT.remove();
        } else {
            outer.resumed = now;
            CURRENT.set(outer);
        }
    }

    /** Closes the current tick. Server thread only. */
    public static void roll() {
        if (!on) {
            return;
        }
        synchronized (LOCK) {
            tick++;
            if (tick - asked >= PATIENCE) {
                on = false;
                ACCOUNTS.clear();
                return;
            }
            measured.add(tick, new long[] {1});
            for (Account account : ACCOUNTS.values()) {
                account.past.add(tick, account.take());
            }
        }
    }

    // Measuring begins with the first question.
    private static void ask() {
        if (!on) {
            measured = new Rolling(1);
            tick = 0;
            on = true;
        }
        asked = tick;
    }

    /** Returns what a plugin cost. */
    static PluginTiming of(String plugin, MetricsWindow window) {
        synchronized (LOCK) {
            ask();
            Account account = ACCOUNTS.get(plugin);
            long[] sums = account == null ? new long[FIELDS] : account.past.sum(window, tick);
            double ticks = Math.max(1, measured.sum(window, tick)[0]) * NANOS;
            return new PluginTiming(plugin, window, (sums[0] + sums[1] + sums[2]) / ticks, sums[0] / ticks,
                    sums[1] / ticks, sums[3] / ticks, sums[4], sums[5]);
        }
    }

    /** Returns the milliseconds per tick all plugins spent in listeners and in tasks. */
    static double[] total(MetricsWindow window) {
        synchronized (LOCK) {
            ask();
            double ticks = Math.max(1, measured.sum(window, tick)[0]) * NANOS;
            double[] out = new double[2];
            for (Account account : ACCOUNTS.values()) {
                long[] sums = account.past.sum(window, tick);
                out[0] += sums[0] / ticks;
                out[1] += sums[1] / ticks;
            }
            return out;
        }
    }
}
