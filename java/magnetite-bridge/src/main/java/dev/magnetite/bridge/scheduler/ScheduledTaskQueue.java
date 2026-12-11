package dev.magnetite.bridge.scheduler;

import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Tick driven queue behind the global, region and entity schedulers, all on the Server thread. */
public final class ScheduledTaskQueue {

    private final TickQueue<ScheduledTaskImpl> queue = new TickQueue<>();
    private final Set<ScheduledTaskImpl> live = ConcurrentHashMap.newKeySet();
    private volatile long currentTick;

    /** Creates an empty queue whose delays count from the start tick. */
    public ScheduledTaskQueue(long startTick) {
        this.currentTick = startTick;
    }

    /** Schedules a task from any thread, failing on a delay below 1 or a disabled plugin. */
    public ScheduledTask schedule(Plugin plugin, Consumer<ScheduledTask> body, @Nullable Runnable retired,
            long delay, long period) {
        Objects.requireNonNull(plugin, "Plugin may not be null");
        Objects.requireNonNull(body, "Task may not be null");
        if (delay < 1) {
            throw new IllegalArgumentException("Delay ticks may not be <= 0");
        }
        if (period < 0) {
            throw new IllegalArgumentException("Period ticks may not be <= 0");
        }
        if (!plugin.isEnabled()) {
            throw new IllegalPluginAccessException("Plugin attempted to register task while disabled");
        }
        ScheduledTaskImpl task = new ScheduledTaskImpl(plugin, body, period, retired);
        live.add(task);
        queue.add(task, currentTick + delay);
        return task;
    }

    /** Runs every task due at a tick. Server thread only. */
    public void tick(long tick) {
        currentTick = tick;
        queue.runDue(tick, task -> {
            if (task.execute()) {
                task.nextRun = tick + task.period();
                return true;
            }
            live.remove(task);
            return false;
        });
    }

    /** Cancels every task of a plugin. */
    public void cancel(Plugin plugin) {
        for (ScheduledTaskImpl task : live) {
            if (task.getOwningPlugin().equals(plugin)) {
                task.cancel();
                live.remove(task);
            }
        }
    }

    /** Cancels every idle task and runs its retired callback. */
    public void retireAll() {
        for (ScheduledTaskImpl task : live) {
            task.retire();
        }
        live.clear();
    }

    /** Cancels every task without retired callbacks. */
    public void cancelAll() {
        for (ScheduledTaskImpl task : live) {
            task.cancel();
        }
        live.clear();
    }
}
