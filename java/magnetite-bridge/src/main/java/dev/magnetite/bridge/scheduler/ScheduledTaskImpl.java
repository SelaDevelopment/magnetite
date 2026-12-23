package dev.magnetite.bridge.scheduler;

import dev.magnetite.bridge.api.PluginCosts;
import io.papermc.paper.threadedregions.scheduler.ScheduledTask;
import java.util.concurrent.Future;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;
import java.util.logging.Level;
import org.bukkit.Bukkit;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** A scheduled task with the idle. */
final class ScheduledTaskImpl extends TickQueue.Entry implements ScheduledTask {

    private static final AtomicLong ORDER = new AtomicLong();

    private final Plugin owner;
    private final Consumer<ScheduledTask> body;
    private final long period;
    private final @Nullable Runnable retired;
    private final AtomicReference<ExecutionState> state = new AtomicReference<>(ExecutionState.IDLE);
    private volatile @Nullable Future<?> timer;

    ScheduledTaskImpl(Plugin owner, Consumer<ScheduledTask> body, long period, @Nullable Runnable retired) {
        super(ORDER.incrementAndGet());
        this.owner = owner;
        this.body = body;
        this.period = period;
        this.retired = retired;
    }

    long period() {
        return period;
    }

    void timer(Future<?> future) {
        this.timer = future;
    }

    /** Runs the body once if the task is idle and returns true when a repeating task runs again. */
    boolean execute() {
        if (!state.compareAndSet(ExecutionState.IDLE, ExecutionState.RUNNING)) {
            return false;
        }
        PluginCosts.Span span = PluginCosts.begin(owner.getName(), PluginCosts.Kind.TASK);
        try {
            body.accept(this);
        } catch (Throwable t) {
            Bukkit.getLogger().log(Level.WARNING,
                    "Scheduled task for " + owner.getPluginMeta().getDisplayName() + " generated an exception", t);
        } finally {
            PluginCosts.end(span);
        }
        if (isRepeatingTask()) {
            if (state.compareAndSet(ExecutionState.RUNNING, ExecutionState.IDLE)) {
                return true;
            }
            state.set(ExecutionState.CANCELLED);
            stopTimer();
            return false;
        }
        state.compareAndSet(ExecutionState.RUNNING, ExecutionState.FINISHED);
        return false;
    }

    /** Cancels an idle task because its entity is gone. */
    void retire() {
        if (state.compareAndSet(ExecutionState.IDLE, ExecutionState.CANCELLED)) {
            stopTimer();
            Runnable callback = retired;
            if (callback != null) {
                try {
                    callback.run();
                } catch (Throwable t) {
                    Bukkit.getLogger().log(Level.WARNING,
                            "Retired callback for " + owner.getPluginMeta().getDisplayName() + " generated an exception", t);
                }
            }
        }
    }

    boolean done() {
        ExecutionState s = state.get();
        return s == ExecutionState.FINISHED || s == ExecutionState.CANCELLED;
    }

    @Override
    public Plugin getOwningPlugin() {
        return owner;
    }

    @Override
    public boolean isRepeatingTask() {
        return period > 0;
    }

    @Override
    public CancelledState cancel() {
        while (true) {
            ExecutionState s = state.get();
            switch (s) {
                case IDLE -> {
                    if (state.compareAndSet(s, ExecutionState.CANCELLED)) {
                        stopTimer();
                        return CancelledState.CANCELLED_BY_CALLER;
                    }
                }
                case RUNNING -> {
                    if (!isRepeatingTask()) {
                        return CancelledState.RUNNING;
                    }
                    if (state.compareAndSet(s, ExecutionState.CANCELLED_RUNNING)) {
                        stopTimer();
                        return CancelledState.NEXT_RUNS_CANCELLED;
                    }
                }
                case CANCELLED -> {
                    return CancelledState.CANCELLED_ALREADY;
                }
                case CANCELLED_RUNNING -> {
                    return CancelledState.NEXT_RUNS_CANCELLED_ALREADY;
                }
                case FINISHED -> {
                    return CancelledState.ALREADY_EXECUTED;
                }
            }
        }
    }

    @Override
    public ExecutionState getExecutionState() {
        return state.get();
    }

    private void stopTimer() {
        Future<?> f = timer;
        if (f != null) {
            f.cancel(false);
        }
    }
}
