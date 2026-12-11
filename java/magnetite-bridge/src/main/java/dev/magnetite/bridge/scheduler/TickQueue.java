package dev.magnetite.bridge.scheduler;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.PriorityQueue;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.function.Predicate;

/** Tick ordered task queue with CraftScheduler rules, tasks added while running wait a tick. */
final class TickQueue<E extends TickQueue.Entry> {

    /** Base of every queued task. */
    abstract static class Entry {
        final long order;
        long nextRun;

        Entry(long order) {
            this.order = order;
        }
    }

    private final ConcurrentLinkedQueue<E> incoming = new ConcurrentLinkedQueue<>();
    private final PriorityQueue<E> due = new PriorityQueue<>(
            Comparator.<E>comparingLong(e -> e.nextRun).thenComparingLong(e -> e.order));

    /** Queues an entry from any thread. */
    void add(E entry, long nextRun) {
        entry.nextRun = nextRun;
        incoming.add(entry);
    }

    /** Runs every entry due at a tick, server thread only. The runner returns true to repeat. */
    void runDue(long tick, Predicate<E> runner) {
        for (E e = incoming.poll(); e != null; e = incoming.poll()) {
            due.add(e);
        }
        List<E> again = null;
        while (!due.isEmpty() && due.peek().nextRun <= tick) {
            E e = due.poll();
            if (runner.test(e)) {
                if (again == null) {
                    again = new ArrayList<>();
                }
                again.add(e);
            }
        }
        if (again != null) {
            due.addAll(again);
        }
    }
}
