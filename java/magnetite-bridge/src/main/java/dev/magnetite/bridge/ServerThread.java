package dev.magnetite.bridge;

import java.util.Queue;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Identity of the Server thread, the one JVM-attached thread that runs all legacy plugin code. */
public final class ServerThread {

    /** Thread name, identical to Paper's. */
    public static final String NAME = "Server thread";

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

    /** Runs a task on the Server thread, at once when called there, else at the next tick. */
    public static void execute(Runnable task) {
        if (isCurrent()) {
            task.run();
        } else {
            QUEUED.add(task);
        }
    }

    /** Runs the tasks queued from other threads. Server thread only, called every tick. */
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
