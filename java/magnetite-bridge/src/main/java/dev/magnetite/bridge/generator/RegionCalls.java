package dev.magnetite.bridge.generator;

import dev.magnetite.bridge.ServerThread;
import java.time.Duration;
import java.util.Queue;
import java.util.concurrent.Callable;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;

/** Calls about entities of limited regions that only the server thread can run. */
public final class RegionCalls {

    /** Longest wait of a worker for one call. */
    static final Duration LONGEST = Duration.ofSeconds(30);

    // Workers often make their next call right after an answer.
    private static final long LINGER = TimeUnit.MICROSECONDS.toNanos(100);

    private static final Queue<FutureTask<?>> QUEUE = new ConcurrentLinkedQueue<>();
    // True after a wait ran out until the server thread serves again.
    private static volatile boolean silent;
    // Only the server thread uses it.
    private static boolean running;

    private RegionCalls() {
    }

    /** Tells the server thread whether it runs such a call now. */
    public static boolean running() {
        return ServerThread.isCurrent() && running;
    }

    /** Runs work on the server thread and waits for its answer. */
    static <T> T run(Callable<T> work, Duration longest) throws Throwable {
        if (ServerThread.isCurrent()) {
            return marked(work);
        }
        if (silent) {
            GeneratorHost.ask();
            throw late();
        }
        FutureTask<T> task = new FutureTask<>(() -> marked(work));
        QUEUE.add(task);
        GeneratorHost.ask();
        try {
            return task.get(longest.toNanos(), TimeUnit.NANOSECONDS);
        } catch (ExecutionException e) {
            throw e.getCause();
        } catch (TimeoutException e) {
            silent = true;
            throw late();
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("Interrupted while waiting for the server thread", e);
        } finally {
            // A call nobody waits for any more never starts.
            task.cancel(false);
            QUEUE.remove(task);
        }
    }

    private static IllegalStateException late() {
        return new IllegalStateException("The server thread did not answer a call about an entity of a limited region");
    }

    private static <T> T marked(Callable<T> work) throws Exception {
        boolean before = running;
        running = true;
        try {
            return work.call();
        } finally {
            running = before;
        }
    }

    /** Runs waiting calls for some time and tells whether more wait. */
    static boolean serve(Duration longest) {
        silent = false;
        long start = System.nanoTime();
        long most = longest.toNanos();
        long idle = start;
        while (System.nanoTime() - start < most) {
            FutureTask<?> task = QUEUE.poll();
            if (task != null) {
                task.run();
                idle = System.nanoTime();
            } else if (System.nanoTime() - idle < LINGER) {
                Thread.onSpinWait();
            } else {
                break;
            }
        }
        return !QUEUE.isEmpty();
    }
}
