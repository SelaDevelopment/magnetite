package dev.magnetite.bridge.scheduler;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.ThreadFactory;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;

/** Threads for async plugin work, shared by the Bukkit and Paper schedulers. */
public final class AsyncPool {

    private final ExecutorService workers;
    private final ScheduledExecutorService timer;

    /** Creates the cached worker pool and the timer thread. */
    public AsyncPool() {
        this.workers = Executors.newCachedThreadPool(named("Craft Scheduler Thread - "));
        this.timer = Executors.newSingleThreadScheduledExecutor(named("Magnetite Async Timer - "));
    }

    /** Returns the shared executor that runs asynchronous tasks. */
    public ExecutorService workers() {
        return workers;
    }

    /** Returns the timer used for wall clock delays. */
    public ScheduledExecutorService timer() {
        return timer;
    }

    /** Stops both executors, waiting a bounded time for running work. */
    public void shutdown(long waitMillis) {
        timer.shutdownNow();
        workers.shutdown();
        try {
            if (!workers.awaitTermination(waitMillis, TimeUnit.MILLISECONDS)) {
                workers.shutdownNow();
            }
        } catch (InterruptedException e) {
            workers.shutdownNow();
            Thread.currentThread().interrupt();
        }
    }

    private static ThreadFactory named(String prefix) {
        AtomicInteger counter = new AtomicInteger();
        return runnable -> {
            Thread t = new Thread(runnable, prefix + counter.incrementAndGet());
            t.setDaemon(true);
            return t;
        };
    }
}
