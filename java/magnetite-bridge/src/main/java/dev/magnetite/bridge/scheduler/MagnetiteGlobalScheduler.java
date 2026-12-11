package dev.magnetite.bridge.scheduler;

import io.papermc.paper.threadedregions.scheduler.GlobalRegionScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.Objects;
import java.util.function.Consumer;
import org.bukkit.plugin.Plugin;

/** Global region scheduler. Tasks run on the Server thread after Bukkit sync tasks. */
public final class MagnetiteGlobalScheduler implements GlobalRegionScheduler {

    private final ScheduledTaskQueue queue;

    /** Creates the scheduler on the queue shared with the region scheduler. */
    public MagnetiteGlobalScheduler(ScheduledTaskQueue queue) {
        this.queue = queue;
    }

    @Override
    public void execute(Plugin plugin, Runnable run) {
        Objects.requireNonNull(run, "Runnable may not be null");
        queue.schedule(plugin, task -> run.run(), null, 1, 0);
    }

    @Override
    public ScheduledTask run(Plugin plugin, Consumer<ScheduledTask> task) {
        return queue.schedule(plugin, task, null, 1, 0);
    }

    @Override
    public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> task, long delayTicks) {
        return queue.schedule(plugin, task, null, delayTicks, 0);
    }

    @Override
    public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> task, long initialDelayTicks,
            long periodTicks) {
        if (periodTicks < 1) {
            throw new IllegalArgumentException("Period ticks may not be <= 0");
        }
        return queue.schedule(plugin, task, null, initialDelayTicks, periodTicks);
    }

    @Override
    public void cancelTasks(Plugin plugin) {
        queue.cancel(plugin);
    }
}
