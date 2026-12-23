package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;

class ServerThreadTest {

    @Test
    void questionsGetAnswersBetweenTicksAndTasksWait() throws Exception {
        AtomicBoolean ran = new AtomicBoolean();
        CompletableFuture<Integer> asked = CompletableFuture.supplyAsync(() -> {
            ServerThread.later(() -> ran.set(true));
            return ServerThread.ask(() -> 7);
        });
        long end = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        while (!asked.isDone() && System.nanoTime() < end) {
            ServerThread.answer();
            Thread.onSpinWait();
        }
        assertEquals(7, asked.get(1, TimeUnit.SECONDS));
        assertFalse(ran.get());
        ServerThread.runQueued();
        assertTrue(ran.get());
    }

    @Test
    void manyQuestionsDoNotHoldTheServerThread() {
        int all = 40;
        AtomicInteger done = new AtomicInteger();
        for (int i = 0; i < all; i++) {
            ServerThread.soon(() -> {
                long end = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(1);
                while (System.nanoTime() < end) {
                    Thread.onSpinWait();
                }
                done.incrementAndGet();
            });
        }
        ServerThread.answer();
        assertTrue(done.get() > 0 && done.get() < all);
        while (done.get() < all) {
            ServerThread.answer();
        }
    }

    @Test
    void aBrokenTaskStopsNoOther() {
        AtomicBoolean ran = new AtomicBoolean();
        ServerThread.soon(() -> {
            throw new IllegalStateException("broken");
        });
        ServerThread.soon(() -> ran.set(true));
        // Logging the first error can take longer than one pass.
        ServerThread.answer();
        ServerThread.answer();
        assertTrue(ran.get());
    }
}
