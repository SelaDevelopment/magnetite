package dev.magnetite.bridge.scheduler;

import io.papermc.paper.threadedregions.scheduler.EntityScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.Objects;
import java.util.function.Consumer;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Entity scheduler that runs after global tasks and retires idle tasks with the entity. */
public final class MagnetiteEntityScheduler implements EntityScheduler {

    private final ScheduledTaskQueue queue;
    private volatile boolean gone;

    /** Creates the scheduler at the current tick. */
    public MagnetiteEntityScheduler(long startTick) {
        this.queue = new ScheduledTaskQueue(startTick);
    }

    /** Runs due tasks. Server thread only. */
    public void tick(long tick) {
        if (!gone) {
            queue.tick(tick);
        }
    }

    /** Marks the entity as gone and retires every pending task. */
    public void retire() {
        gone = true;
        queue.retireAll();
    }

    /** Cancels every task of a plugin. */
    public void cancel(Plugin plugin) {
        queue.cancel(plugin);
    }

    private @Nullable ScheduledTask schedule(Plugin plugin, Consumer<ScheduledTask> task, @Nullable Runnable retiredCallback,
            long delay, long period) {
        if (gone) {
            return null;
        }
        ScheduledTask scheduled = queue.schedule(plugin, task, retiredCallback, delay, period);
        if (gone) {
            queue.retireAll();
        }
        return scheduled;
    }

    @Override
    public boolean execute(Plugin plugin, Runnable run, @Nullable Runnable retired, long delay) {
        Objects.requireNonNull(run, "Runnable may not be null");
        return schedule(plugin, task -> run.run(), retired, Math.max(delay, 1), 0) != null;
    }

    @Override
    public @Nullable ScheduledTask run(Plugin plugin, Consumer<ScheduledTask> task, @Nullable Runnable retired) {
        return schedule(plugin, task, retired, 1, 0);
    }

    @Override
    public @Nullable ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> task, @Nullable Runnable retired,
            long delayTicks) {
        return schedule(plugin, task, retired, delayTicks, 0);
    }

    @Override
    public @Nullable ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> task, @Nullable Runnable retired,
            long initialDelayTicks, long periodTicks) {
        if (periodTicks < 1) {
            throw new IllegalArgumentException("Period ticks may not be <= 0");
        }
        return schedule(plugin, task, retired, initialDelayTicks, periodTicks);
    }
}
