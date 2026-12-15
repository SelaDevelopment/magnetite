package dev.magnetite.bridge.server;

import io.papermc.paper.dialog.DialogResponseView;
import io.papermc.paper.registry.data.dialog.action.DialogActionCallback;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.nbt.api.BinaryTagHolder;
import net.kyori.adventure.text.event.ClickCallback;
import net.kyori.adventure.text.event.ClickEvent;
import org.jspecify.annotations.Nullable;

/** The Adventure click callback provider, running a callback while it has uses left. */
public final class ClickCallbacks implements ClickCallback.Provider {

    /** The click action of dialog buttons that run a callback. */
    public static final Key DIALOG_CLICK = Key.key("paper", "click_callback");

    private static final Map<UUID, Stored> CALLBACKS = new ConcurrentHashMap<>();
    private static final AtomicInteger ADDED = new AtomicInteger();
    private static final DialogResponseView NO_ANSWER = new EmptyAnswer();

    /** Creates the provider. Called by the service loader. */
    public ClickCallbacks() {
    }

    @Override
    public ClickEvent<?> create(ClickCallback<Audience> callback, ClickCallback.Options options) {
        return ClickEvent.runCommand("/paper:callback " + add(callback, options));
    }

    /** Keeps a callback under a new id and drops expired ones now and then. */
    static UUID add(ClickCallback<Audience> callback, ClickCallback.Options options) {
        return store((view, audience) -> callback.accept(audience), options);
    }

    /** Keeps a dialog callback and returns the data its button sends back. */
    public static BinaryTagHolder addDialog(DialogActionCallback callback, ClickCallback.Options options) {
        return BinaryTagHolder.binaryTagHolder("{id:\"" + store(callback, options) + "\"}");
    }

    private static UUID store(DialogActionCallback callback, ClickCallback.Options options) {
        if (ADDED.incrementAndGet() % 100 == 0) {
            CALLBACKS.values().removeIf(stored -> !stored.valid());
        }
        UUID id = UUID.randomUUID();
        CALLBACKS.put(id, new Stored(callback, options));
        return id;
    }

    /** Runs a callback for whoever clicked it, when it is still valid. */
    static void run(Audience audience, UUID id) {
        run(audience, id, NO_ANSWER);
    }

    /** Runs the callback of a dialog button, when the answer names one. */
    static void runDialog(Audience audience, DialogResponseView answer) {
        String id = answer.getText("id");
        if (id != null) {
            try {
                run(audience, UUID.fromString(id), answer);
            } catch (IllegalArgumentException ignored) {
                // The client sent no callback id.
            }
        }
    }

    private static void run(Audience audience, UUID id, DialogResponseView answer) {
        Stored stored = CALLBACKS.get(id);
        if (stored == null) {
            return;
        }
        if (!stored.valid()) {
            CALLBACKS.remove(id);
            return;
        }
        stored.takeUse();
        stored.callback.accept(answer, audience);
    }

    // The answer of a click that came from text.
    private record EmptyAnswer() implements DialogResponseView {

        @Override
        public BinaryTagHolder payload() {
            return BinaryTagHolder.binaryTagHolder("{}");
        }

        @Override
        public @Nullable String getText(String key) {
            return null;
        }

        @Override
        public @Nullable Boolean getBoolean(String key) {
            return null;
        }

        @Override
        public @Nullable Float getFloat(String key) {
            return null;
        }
    }

    // One callback with its remaining uses and its end of life.
    private static final class Stored {

        private final DialogActionCallback callback;
        private final long startedAt = System.nanoTime();
        private final long lifetime;
        private int remainingUses;

        Stored(DialogActionCallback callback, ClickCallback.Options options) {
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
