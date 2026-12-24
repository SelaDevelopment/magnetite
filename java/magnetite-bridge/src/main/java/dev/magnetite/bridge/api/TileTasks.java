package dev.magnetite.bridge.api;

import java.util.Objects;
import java.util.Queue;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The tasks plugins put on tiles. */
public final class TileTasks {

    /** The tick number with which Rust asks for the tasks. */
    public static final long TICK = -2;

    private static final AtomicLong NUMBERS = new AtomicLong();
    private static final Queue<Work> WAITING = new ConcurrentLinkedQueue<>();
    private static final AtomicBoolean TOLD = new AtomicBoolean();
    // Only the Server thread reads and writes it.
    private static @Nullable Work running;

    /** One task on a tile. */
    record Work(long number, Plugin plugin, LiveTile tile, Runnable task, CompletableFuture<Void> future) {
    }

    private TileTasks() {
    }

    /** Puts a task on a tile from any thread. */
    static CompletableFuture<Void> add(Plugin plugin, LiveTile tile, Runnable task) {
        Objects.requireNonNull(plugin, "Plugin may not be null");
        Objects.requireNonNull(task, "Task may not be null");
        if (!plugin.isEnabled()) {
            throw new IllegalPluginAccessException("Plugin attempted to register task while disabled");
        }
        Work work = new Work(NUMBERS.incrementAndGet(), plugin, tile, task, new CompletableFuture<>());
        WAITING.add(work);
        if (TOLD.compareAndSet(false, true)) {
            TileCall.ask(TileCall.RUN, 0);
        }
        return work.future();
    }

    /** Returns the task the Server thread runs now. */
    static @Nullable Work running() {
        return running;
    }

    /** Runs the tasks that waited when it was called. */
    public static void run() {
        TOLD.set(false);
        for (int left = WAITING.size(); left > 0; left--) {
            Work work = WAITING.poll();
            if (work != null && !work.future().isDone()) {
                run(work);
            }
        }
    }

    private static void run(Work work) {
        if (!work.plugin().isEnabled()) {
            work.future().cancel(false);
            return;
        }
        PluginCosts.Span span = PluginCosts.begin(work.plugin().getName(), PluginCosts.Kind.TASK);
        running = work;
        try {
            if (!work.tile().isOpen()) {
                throw new IllegalStateException("The world " + work.tile().world().getName() + " is closed");
            }
            work.task().run();
            work.future().complete(null);
        } catch (Throwable t) {
            // Nobody else would see the error.
            if (work.future().getNumberOfDependents() == 0) {
                Bukkit.getLogger().log(Level.WARNING, "Tile task for " + work.plugin().getPluginMeta().getDisplayName()
                        + " generated an exception", t);
            }
            work.future().completeExceptionally(t);
        } finally {
            running = null;
            PluginCosts.end(span);
        }
    }

    /** Cancels the tasks of a plugin that still wait. */
    public static void cancel(Plugin plugin) {
        for (Work work : WAITING) {
            if (work.plugin() == plugin && WAITING.remove(work)) {
                work.future().cancel(false);
            }
        }
    }
}
