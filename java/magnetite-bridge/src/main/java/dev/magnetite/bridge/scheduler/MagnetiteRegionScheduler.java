package dev.magnetite.bridge.scheduler;

import io.papermc.paper.threadedregions.scheduler.RegionScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.Objects;
import java.util.function.Consumer;
import org.bukkit.World;
import org.bukkit.plugin.Plugin;

/** Region scheduler. The spike has one region, so it shares the global queue. */
public final class MagnetiteRegionScheduler implements RegionScheduler {

    private final ScheduledTaskQueue queue;

    /** Creates the scheduler on the queue shared with the global scheduler. */
    public MagnetiteRegionScheduler(ScheduledTaskQueue queue) {
        this.queue = queue;
    }

    @Override
    public void execute(Plugin plugin, World world, int chunkX, int chunkZ, Runnable run) {
        Objects.requireNonNull(world, "World may not be null");
        Objects.requireNonNull(run, "Runnable may not be null");
        queue.schedule(plugin, task -> run.run(), null, 1, 0);
    }

    @Override
    public ScheduledTask run(Plugin plugin, World world, int chunkX, int chunkZ, Consumer<ScheduledTask> task) {
        Objects.requireNonNull(world, "World may not be null");
        return queue.schedule(plugin, task, null, 1, 0);
    }

    @Override
    public ScheduledTask runDelayed(Plugin plugin, World world, int chunkX, int chunkZ,
            Consumer<ScheduledTask> task, long delayTicks) {
        Objects.requireNonNull(world, "World may not be null");
        return queue.schedule(plugin, task, null, delayTicks, 0);
    }

    @Override
    public ScheduledTask runAtFixedRate(Plugin plugin, World world, int chunkX, int chunkZ,
            Consumer<ScheduledTask> task, long initialDelayTicks, long periodTicks) {
        Objects.requireNonNull(world, "World may not be null");
        if (periodTicks < 1) {
            throw new IllegalArgumentException("Period ticks may not be <= 0");
        }
        return queue.schedule(plugin, task, null, initialDelayTicks, periodTicks);
    }
}
