package dev.magnetite.bridge.scheduler;

import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;
import java.util.function.Consumer;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;

/** Async scheduler. Wall clock delays on the timer thread, bodies on the shared pool. */
public final class MagnetiteAsyncScheduler implements AsyncScheduler {

    private final AsyncPool pool;
    private final Set<ScheduledTaskImpl> live = ConcurrentHashMap.newKeySet();

    /** Creates the scheduler on the shared async pool. */
    public MagnetiteAsyncScheduler(AsyncPool pool) {
        this.pool = pool;
    }

    private ScheduledTaskImpl create(Plugin plugin, Consumer<ScheduledTask> body, long period) {
        Objects.requireNonNull(plugin, "Plugin may not be null");
        Objects.requireNonNull(body, "Task may not be null");
        if (!plugin.isEnabled()) {
            throw new IllegalPluginAccessException("Plugin attempted to register task while disabled");
        }
        ScheduledTaskImpl task = new ScheduledTaskImpl(plugin, body, period, null);
        live.add(task);
        return task;
    }

    private void runOnce(ScheduledTaskImpl task) {
        pool.workers().execute(() -> {
            task.execute();
            if (task.done()) {
                live.remove(task);
            }
        });
    }

    @Override
    public ScheduledTask runNow(Plugin plugin, Consumer<ScheduledTask> task) {
        ScheduledTaskImpl t = create(plugin, task, 0);
        runOnce(t);
        return t;
    }

    @Override
    public ScheduledTask runDelayed(Plugin plugin, Consumer<ScheduledTask> task, long delay, TimeUnit unit) {
        Objects.requireNonNull(unit, "Time unit may not be null");
        if (delay < 0) {
            throw new IllegalArgumentException("Delay may not be < 0");
        }
        ScheduledTaskImpl t = create(plugin, task, 0);
        t.timer(pool.timer().schedule(() -> runOnce(t), delay, unit));
        return t;
    }

    @Override
    public ScheduledTask runAtFixedRate(Plugin plugin, Consumer<ScheduledTask> task, long initialDelay, long period,
            TimeUnit unit) {
        Objects.requireNonNull(unit, "Time unit may not be null");
        if (initialDelay < 0) {
            throw new IllegalArgumentException("Initial delay may not be < 0");
        }
        if (period <= 0) {
            throw new IllegalArgumentException("Period may not be <= 0");
        }
        ScheduledTaskImpl t = create(plugin, task, unit.toNanos(period));
        t.timer(pool.timer().scheduleAtFixedRate(() -> runOnce(t), initialDelay, period, unit));
        return t;
    }

    @Override
    public void cancelTasks(Plugin plugin) {
        for (ScheduledTaskImpl task : live) {
            if (task.getOwningPlugin().equals(plugin)) {
                task.cancel();
                live.remove(task);
            }
        }
    }

    /** Cancels every task. Called on shutdown. */
    public void cancelAll() {
        for (ScheduledTaskImpl task : live) {
            task.cancel();
        }
        live.clear();
    }
}
