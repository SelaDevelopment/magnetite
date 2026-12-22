package dev.magnetite.bridge;

import java.util.Queue;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.function.Supplier;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Identity of the Server thread. */
public final class ServerThread {

    /** Thread name. */
    public static final String NAME = "Server thread";

    private static final int PATIENCE = 15;

    private static volatile @Nullable Thread thread;
    private static final Queue<Runnable> QUEUED = new ConcurrentLinkedQueue<>();

    private ServerThread() {
    }

    /** Records the calling thread as the Server thread. Called once by the bootstrap. */
    static synchronized void adopt(Thread current) {
        if (thread != null) {
            throw new IllegalStateException("Server thread already adopted");
        }
        current.setName(NAME);
        thread = current;
    }

    /** Tells whether the caller is the Server thread. */
    public static boolean isCurrent() {
        return Thread.currentThread() == thread;
    }

    /** Returns the Server thread. */
    public static Thread get() {
        Thread t = thread;
        if (t == null) {
            throw new IllegalStateException("Server thread not adopted yet");
        }
        return t;
    }

    /** Runs a task on the Server thread. */
    public static void execute(Runnable task) {
        if (isCurrent()) {
            task.run();
        } else {
            QUEUED.add(task);
        }
    }

    /** Runs a task on the Server thread after what runs now. */
    public static void later(Runnable task) {
        QUEUED.add(task);
    }

    /** Returns what a question finds on the Server thread. Fails when no answer comes. */
    public static <T> T ask(Supplier<T> question) {
        if (isCurrent()) {
            return question.get();
        }
        CompletableFuture<T> answer = new CompletableFuture<>();
        QUEUED.add(() -> {
            try {
                answer.complete(question.get());
            } catch (RuntimeException e) {
                answer.completeExceptionally(e);
            }
        });
        try {
            return answer.get(PATIENCE, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new IllegalStateException("Interrupted while waiting for the Server thread", e);
        } catch (ExecutionException e) {
            throw new IllegalStateException("The Server thread could not answer", e.getCause());
        } catch (TimeoutException e) {
            throw new IllegalStateException("The Server thread did not answer in " + PATIENCE + " seconds", e);
        }
    }

    /** Runs a task on the Server thread and waits for its end. */
    public static void run(Runnable task) {
        ask(() -> {
            task.run();
            return true;
        });
    }

    /** Runs the tasks queued from other threads. Server thread only. */
    public static void runQueued() {
        for (Runnable task = QUEUED.poll(); task != null; task = QUEUED.poll()) {
            try {
                task.run();
            } catch (RuntimeException e) {
                Logger.getLogger("Minecraft").log(Level.WARNING, "A queued server task failed", e);
            }
        }
    }
}
