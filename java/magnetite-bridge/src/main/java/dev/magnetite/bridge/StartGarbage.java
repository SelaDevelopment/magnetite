package dev.magnetite.bridge;

import java.time.Duration;
import org.bukkit.Bukkit;

/** Frees what the start left on the Java heap. */
final class StartGarbage {

    // The server finishes its start and plugins run their first tasks.
    private static final Duration WAIT = Duration.ofSeconds(3);

    private StartGarbage() {
    }

    /** Collects once unless somebody plays already. */
    static void clearSoon() {
        Thread.ofPlatform().daemon().name("Magnetite start cleanup").start(() -> {
            try {
                Thread.sleep(WAIT);
            } catch (InterruptedException e) {
                return;
            }
            if (Bukkit.getOnlinePlayers().isEmpty()) {
                System.gc();
            }
        });
    }
}
