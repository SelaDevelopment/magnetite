package dev.magnetite.bridge.server;

import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.text.event.ClickCallback;
import net.kyori.adventure.text.event.ClickEvent;

/** The Adventure click callback provider, like Paper, running a callback while it has uses left. */
public final class ClickCallbacks implements ClickCallback.Provider {

    private static final Map<UUID, Stored> CALLBACKS = new ConcurrentHashMap<>();
    private static final AtomicInteger ADDED = new AtomicInteger();

    /** Creates the provider. Called by the service loader. */
    public ClickCallbacks() {
    }

    @Override
    public ClickEvent<?> create(ClickCallback<Audience> callback, ClickCallback.Options options) {
        return ClickEvent.runCommand("/paper:callback " + add(callback, options));
    }

    /** Keeps a callback under a new id and drops expired ones now and then. */
    static UUID add(ClickCallback<Audience> callback, ClickCallback.Options options) {
        if (ADDED.incrementAndGet() % 100 == 0) {
            CALLBACKS.values().removeIf(stored -> !stored.valid());
        }
        UUID id = UUID.randomUUID();
        CALLBACKS.put(id, new Stored(callback, options));
        return id;
    }

    /** Runs a callback for whoever clicked it, when it is still valid. */
    static void run(Audience audience, UUID id) {
        Stored stored = CALLBACKS.get(id);
        if (stored == null) {
            return;
        }
        if (!stored.valid()) {
            CALLBACKS.remove(id);
            return;
        }
        stored.takeUse();
        stored.callback.accept(audience);
    }

    // One callback with its remaining uses and its end of life.
    private static final class Stored {

        private final ClickCallback<Audience> callback;
        private final long startedAt = System.nanoTime();
        private final long lifetime;
        private int remainingUses;

        Stored(ClickCallback<Audience> callback, ClickCallback.Options options) {
            long nanos = options.lifetime().toNanos();
            this.callback = callback;
            this.lifetime = nanos <= 0 ? Long.MAX_VALUE : nanos;
            this.remainingUses = options.uses();
        }

        synchronized void takeUse() {
            if (remainingUses != ClickCallback.UNLIMITED_USES) {
                remainingUses--;
            }
        }

        synchronized boolean valid() {
            boolean uses = remainingUses == ClickCallback.UNLIMITED_USES || remainingUses > 0;
            return uses && System.nanoTime() - startedAt < lifetime;
        }
    }
}
