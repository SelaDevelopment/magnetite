package dev.magnetite.bridge.scheduler;

import com.destroystokyo.paper.exception.ServerSchedulerException;
import dev.magnetite.bridge.api.PluginCosts;
import dev.magnetite.bridge.server.Faults;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.plugin.Plugin;
import org.bukkit.scheduler.BukkitTask;
import org.jspecify.annotations.Nullable;

/** A Bukkit task, sync or async. */
final class SchedulerTask extends TickQueue.Entry implements BukkitTask {

    private final MagnetiteScheduler scheduler;
    private final int id;
    private final Plugin owner;
    private final @Nullable Runnable runnable;
    private final @Nullable Consumer<? super BukkitTask> consumer;
    private final boolean sync;
    private final long period;
    private final AtomicInteger running = new AtomicInteger();
    private volatile boolean cancelled;
    private volatile boolean finished;

    SchedulerTask(MagnetiteScheduler scheduler, int id, Plugin owner, @Nullable Runnable runnable,
            @Nullable Consumer<? super BukkitTask> consumer, boolean sync, long period) {
        super(id);
        this.scheduler = scheduler;
        this.id = id;
        this.owner = owner;
        this.runnable = runnable;
        this.consumer = consumer;
        this.sync = sync;
        this.period = period;
    }

    long period() {
        return period;
    }

    boolean repeating() {
        return period > 0;
    }

    boolean finished() {
        return finished;
    }

    boolean running() {
        return running.get() > 0;
    }

    void markCancelled() {
        cancelled = true;
    }

    /** Runs the body once and logs anything it throws. */
    void execute() {
        if (cancelled) {
            return;
        }
        running.incrementAndGet();
        MagnetiteScheduler.Worker worker = sync ? null
                : new MagnetiteScheduler.Worker(id, owner, Thread.currentThread());
        if (worker != null) {
            scheduler.started(worker);
        }
        PluginCosts.Span span = PluginCosts.begin(owner.getName(), PluginCosts.Kind.TASK);
        try {
            if (runnable != null) {
                runnable.run();
            } else if (consumer != null) {
                consumer.accept(this);
            }
        } catch (Throwable t) {
            Bukkit.getLogger().log(Level.WARNING,
                    "Task #" + id + " for " + owner.getPluginMeta().getDisplayName() + " generated an exception", t);
            Faults.report(new ServerSchedulerException(t, this));
        } finally {
            PluginCosts.end(span);
            if (worker != null) {
                scheduler.stopped(worker);
            }
            running.decrementAndGet();
            if (!repeating()) {
                finished = true;
                scheduler.forget(this);
            }
        }
    }

    @Override
    public int getTaskId() {
        return id;
    }

    @Override
    public Plugin getOwner() {
        return owner;
    }

    @Override
    public boolean isSync() {
        return sync;
    }

    @Override
    public boolean isCancelled() {
        return cancelled;
    }

    @Override
    public void cancel() {
        scheduler.cancelTask(id);
    }

    @Override
    public String toString() {
        return "SchedulerTask{id=" + id + ", owner=" + owner.getName() + ", sync=" + sync + ", period=" + period + "}";
    }
}
