package dev.magnetite.bridge.scheduler;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.base.AbstractScheduler;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.Callable;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.Future;
import java.util.concurrent.FutureTask;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;
import org.bukkit.scheduler.BukkitRunnable;
import org.bukkit.scheduler.BukkitTask;
import org.bukkit.scheduler.BukkitWorker;
import org.jspecify.annotations.Nullable;

/** The Bukkit scheduler. Sync tasks run on the Server thread ordered like CraftScheduler. */
@SuppressWarnings("deprecation")
public final class MagnetiteScheduler extends AbstractScheduler {

    private final AtomicInteger ids = new AtomicInteger(1);
    private final TickQueue<SchedulerTask> queue = new TickQueue<>();
    private final ConcurrentHashMap<Integer, SchedulerTask> tasks = new ConcurrentHashMap<>();
    private final Set<Worker> workers = ConcurrentHashMap.newKeySet();
    private final AsyncPool pool;
    private volatile long currentTick;

    /** Creates the scheduler on the shared async pool. */
    public MagnetiteScheduler(long startTick, AsyncPool pool) {
        this.currentTick = startTick;
        this.pool = pool;
    }

    /** Runs every task due at a tick. Server thread only. */
    public void heartbeat(long tick) {
        currentTick = tick;
        ServerThread.runQueued();
        queue.runDue(tick, task -> {
            if (task.isCancelled()) {
                return false;
            }
            if (task.isSync()) {
                task.execute();
            } else {
                pool.workers().execute(task::execute);
            }
            if (task.repeating() && !task.isCancelled()) {
                task.nextRun = tick + task.period();
                return true;
            }
            return false;
        });
    }

    /** Cancels every task. Called on shutdown. */
    public void cancelAll() {
        for (SchedulerTask task : tasks.values()) {
            task.markCancelled();
        }
        tasks.clear();
    }

    void forget(SchedulerTask task) {
        tasks.remove(task.getTaskId(), task);
    }

    private SchedulerTask schedule(Plugin plugin, @Nullable Runnable runnable,
            @Nullable Consumer<? super BukkitTask> consumer, boolean sync, long delay, long period) {
        Objects.requireNonNull(plugin, "Plugin cannot be null");
        if (runnable == null && consumer == null) {
            throw new IllegalArgumentException("Task cannot be null");
        }
        if (!plugin.isEnabled()) {
            throw new IllegalPluginAccessException("Plugin attempted to register task while disabled");
        }
        SchedulerTask task = new SchedulerTask(this, ids.getAndIncrement(), plugin, runnable, consumer, sync, period);
        tasks.put(task.getTaskId(), task);
        long wait = Math.max(delay, 0);
        if (!sync && wait == 0 && period <= 0) {
            pool.workers().execute(task::execute);
        } else {
            queue.add(task, currentTick + wait);
        }
        return task;
    }

    private static long timerPeriod(long period) {
        if (period == 0) {
            return 1;
        }
        return period < 0 ? -1 : period;
    }

    @Override
    public BukkitTask runTask(Plugin plugin, Runnable task) {
        return schedule(plugin, task, null, true, 0, -1);
    }

    @Override
    public void runTask(Plugin plugin, Consumer<? super BukkitTask> task) {
        schedule(plugin, null, task, true, 0, -1);
    }

    @Override
    public BukkitTask runTask(Plugin plugin, BukkitRunnable task) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTask(Plugin)");
    }

    @Override
    public BukkitTask runTaskAsynchronously(Plugin plugin, Runnable task) {
        return schedule(plugin, task, null, false, 0, -1);
    }

    @Override
    public void runTaskAsynchronously(Plugin plugin, Consumer<? super BukkitTask> task) {
        schedule(plugin, null, task, false, 0, -1);
    }

    @Override
    public BukkitTask runTaskAsynchronously(Plugin plugin, BukkitRunnable task) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskAsynchronously(Plugin)");
    }

    @Override
    public BukkitTask runTaskLater(Plugin plugin, Runnable task, long delay) {
        return schedule(plugin, task, null, true, delay, -1);
    }

    @Override
    public void runTaskLater(Plugin plugin, Consumer<? super BukkitTask> task, long delay) {
        schedule(plugin, null, task, true, delay, -1);
    }

    @Override
    public BukkitTask runTaskLater(Plugin plugin, BukkitRunnable task, long delay) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskLater(Plugin, long)");
    }

    @Override
    public BukkitTask runTaskLaterAsynchronously(Plugin plugin, Runnable task, long delay) {
        return schedule(plugin, task, null, false, delay, -1);
    }

    @Override
    public void runTaskLaterAsynchronously(Plugin plugin, Consumer<? super BukkitTask> task, long delay) {
        schedule(plugin, null, task, false, delay, -1);
    }

    @Override
    public BukkitTask runTaskLaterAsynchronously(Plugin plugin, BukkitRunnable task, long delay) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskLaterAsynchronously(Plugin, long)");
    }

    @Override
    public BukkitTask runTaskTimer(Plugin plugin, Runnable task, long delay, long period) {
        return schedule(plugin, task, null, true, delay, timerPeriod(period));
    }

    @Override
    public void runTaskTimer(Plugin plugin, Consumer<? super BukkitTask> task, long delay, long period) {
        schedule(plugin, null, task, true, delay, timerPeriod(period));
    }

    @Override
    public BukkitTask runTaskTimer(Plugin plugin, BukkitRunnable task, long delay, long period) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskTimer(Plugin, long, long)");
    }

    @Override
    public BukkitTask runTaskTimerAsynchronously(Plugin plugin, Runnable task, long delay, long period) {
        return schedule(plugin, task, null, false, delay, timerPeriod(period));
    }

    @Override
    public void runTaskTimerAsynchronously(Plugin plugin, Consumer<? super BukkitTask> task, long delay, long period) {
        schedule(plugin, null, task, false, delay, timerPeriod(period));
    }

    @Override
    public BukkitTask runTaskTimerAsynchronously(Plugin plugin, BukkitRunnable task, long delay, long period) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskTimerAsynchronously(Plugin, long, long)");
    }

    @Override
    public int scheduleSyncDelayedTask(Plugin plugin, Runnable task, long delay) {
        return runTaskLater(plugin, task, delay).getTaskId();
    }

    @Override
    public int scheduleSyncDelayedTask(Plugin plugin, Runnable task) {
        return runTask(plugin, task).getTaskId();
    }

    @Override
    public int scheduleSyncDelayedTask(Plugin plugin, BukkitRunnable task, long delay) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskLater(Plugin, long)");
    }

    @Override
    public int scheduleSyncDelayedTask(Plugin plugin, BukkitRunnable task) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTask(Plugin)");
    }

    @Override
    public int scheduleSyncRepeatingTask(Plugin plugin, Runnable task, long delay, long period) {
        return runTaskTimer(plugin, task, delay, period).getTaskId();
    }

    @Override
    public int scheduleSyncRepeatingTask(Plugin plugin, BukkitRunnable task, long delay, long period) {
        throw new UnsupportedOperationException("Use BukkitRunnable#runTaskTimer(Plugin, long, long)");
    }

    @Override
    public int scheduleAsyncDelayedTask(Plugin plugin, Runnable task, long delay) {
        return runTaskLaterAsynchronously(plugin, task, delay).getTaskId();
    }

    @Override
    public int scheduleAsyncDelayedTask(Plugin plugin, Runnable task) {
        return runTaskAsynchronously(plugin, task).getTaskId();
    }

    @Override
    public int scheduleAsyncRepeatingTask(Plugin plugin, Runnable task, long delay, long period) {
        return runTaskTimerAsynchronously(plugin, task, delay, period).getTaskId();
    }

    @Override
    public <T> Future<T> callSyncMethod(Plugin plugin, Callable<T> task) {
        Objects.requireNonNull(task, "Task cannot be null");
        FutureTask<T> future = new FutureTask<>(task);
        schedule(plugin, future, null, true, 0, -1);
        return future;
    }

    @Override
    public void cancelTask(int taskId) {
        SchedulerTask task = tasks.remove(taskId);
        if (task != null) {
            task.markCancelled();
        }
    }

    @Override
    public void cancelTasks(Plugin plugin) {
        tasks.values().removeIf(task -> {
            if (task.getOwner().equals(plugin)) {
                task.markCancelled();
                return true;
            }
            return false;
        });
    }

    @Override
    public boolean isCurrentlyRunning(int taskId) {
        SchedulerTask task = tasks.get(taskId);
        return task != null && task.running();
    }

    @Override
    public boolean isQueued(int taskId) {
        SchedulerTask task = tasks.get(taskId);
        return task != null && !task.isCancelled() && !task.finished();
    }

    @Override
    public List<BukkitWorker> getActiveWorkers() {
        return List.copyOf(workers);
    }

    /** An async task running on a pool thread, like the CraftBukkit worker. */
    record Worker(int getTaskId, Plugin getOwner, Thread getThread) implements BukkitWorker {
    }

    /** Records an async run while it lasts. */
    void started(Worker worker) {
        workers.add(worker);
    }

    /** Drops a finished async run. */
    void stopped(Worker worker) {
        workers.remove(worker);
    }

    @Override
    public List<BukkitTask> getPendingTasks() {
        List<BukkitTask> pending = new ArrayList<>();
        for (SchedulerTask task : tasks.values()) {
            if (!task.isCancelled() && !task.finished()) {
                pending.add(task);
            }
        }
        pending.sort(Comparator.comparingInt(BukkitTask::getTaskId));
        return pending;
    }

    @Override
    public Executor getMainThreadExecutor(Plugin plugin) {
        Objects.requireNonNull(plugin, "Plugin cannot be null");
        return command -> runTask(plugin, command);
    }
}
