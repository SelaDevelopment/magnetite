package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonObject;
import dev.magnetite.bridge.dialog.DialogNbt;
import dev.magnetite.bridge.dialog.InlineDialog;
import dev.magnetite.bridge.lifecycle.EventType;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.registry.GameData;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.dialog.DialogRegistryEntry;
import io.papermc.paper.registry.event.RegistryComposeEvent;
import io.papermc.paper.registry.event.RegistryEntryAddEvent;
import io.papermc.paper.registry.event.RegistryFactory;
import io.papermc.paper.registry.event.WritableRegistry;
import io.papermc.paper.registry.tag.Tag;
import io.papermc.paper.registry.tag.TagKey;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.Keyed;
import org.jspecify.annotations.Nullable;

/** Fires the registry events of one registry and hands the result to the server. */
@SuppressWarnings({"unchecked", "rawtypes"})
public final class RegistryRound {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final String ADD = "registry_entry_add/";
    private static final String COMPOSE = "registry_compose/";

    private static boolean done;

    private final EntryShape shape;
    private final @Nullable EventType<?, ?, ?> add;
    private final @Nullable EventType<?, ?, ?> compose;
    private final Map<String, JsonObject> entries;

    private RegistryRound(EntryShape shape, @Nullable EventType<?, ?, ?> add,
            @Nullable EventType<?, ?, ?> compose) {
        this.shape = shape;
        this.add = add;
        this.compose = compose;
        this.entries = BootstrapHost.entries(shape.registry());
    }

    /** An entry is about to join a registry. */
    private record Adding<T, B extends RegistryBuilder<T>>(RegistryKey<T> registryKey, TypedKey<T> key, B builder)
            implements RegistryEntryAddEvent<T, B> {

        @Override
        public <V extends Keyed> Tag<V> getOrCreateTag(TagKey<V> tagKey) {
            return factory().getOrCreateTag(tagKey);
        }

        @Override
        public RegistryFactory factory() {
            return EventRegistryFactory.INSTANCE;
        }
    }

    /** Every vanilla entry of a registry is there. */
    private record Composing<T, B extends RegistryBuilder<T>>(RegistryKey<T> registryKey,
            WritableRegistry<T, B> registry) implements RegistryComposeEvent<T, B> {

        @Override
        public <V extends Keyed> Tag<V> getOrCreateTag(TagKey<V> tagKey) {
            return factory().getOrCreateTag(tagKey);
        }

        @Override
        public RegistryFactory factory() {
            return EventRegistryFactory.INSTANCE;
        }
    }

    /** Runs every registry event. The registries take entries only once. */
    public static void runAll() {
        if (!done) {
            done = true;
            round();
        }
    }

    static void round() {
        boolean changed = false;
        for (EntryShape shape : EntryShape.ALL) {
            EventType<?, ?, ?> add = Lifecycle.handled(ADD + shape.registry().key().asString());
            EventType<?, ?, ?> compose = Lifecycle.handled(COMPOSE + shape.registry().key().asString());
            if (add != null || compose != null) {
                new RegistryRound(shape, add, compose).run();
                changed = true;
            }
        }
        EventType<?, ?, ?> dialogs = Lifecycle.handled(COMPOSE + RegistryKey.DIALOG.key().asString());
        if (dialogs != null) {
            Dialogs registry = new Dialogs(BootstrapHost.entries(RegistryKey.DIALOG));
            Lifecycle.fire(dialogs, new Composing<>(RegistryKey.DIALOG, registry));
            changed = true;
        }
        for (String missing : List.of(ADD + RegistryKey.DIALOG.key(), ADD + RegistryKey.GAME_EVENT.key(),
                COMPOSE + RegistryKey.GAME_EVENT.key())) {
            if (Lifecycle.handled(missing) != null) {
                LOGGER.warning("Magnetite does not run the handlers of " + missing);
            }
        }
        if (changed) {
            GameData.forgetEntries();
        }
    }

    private void run() {
        if (add != null) {
            for (Map.Entry<String, JsonObject> entry : entries.entrySet()) {
                try {
                    JsonObject before = entry.getValue();
                    JsonObject after = adding(entry.getKey(), before.deepCopy());
                    if (!after.equals(before)) {
                        define(entry.getKey(), after);
                    }
                } catch (RuntimeException e) {
                    LOGGER.log(Level.SEVERE, "Could not change " + entry.getKey(), e);
                }
            }
        }
        if (compose != null) {
            Lifecycle.fire(compose, new Composing(shape.registry(), new Writable()));
        }
    }

    private void define(String key, JsonObject data) {
        BootstrapHost.define(shape.registry(), key, data);
        entries.put(key, data);
    }

    // Lets the handlers of the add event change an entry.
    private JsonObject adding(String key, JsonObject data) {
        EventType<?, ?, ?> type = add;
        if (type == null) {
            return data;
        }
        EntryBuilder builder = new EntryBuilder(shape, data);
        RegistryKey registry = shape.registry();
        Lifecycle.fire(type, new Adding(registry, TypedKey.create(registry, key), (RegistryBuilder) builder.builder()));
        return builder.finish();
    }

    private static void refuseTaken(Map<String, ?> entries, String key) {
        if (entries.containsKey(key)) {
            throw new IllegalStateException("Adding duplicate key '" + key + "' to registry");
        }
    }

    /** The registry a compose handler adds entries to. */
    private final class Writable implements WritableRegistry {

        @Override
        public void registerWith(TypedKey key, Consumer value) {
            String name = key.key().asString();
            refuseTaken(entries, name);
            Factory factory = new Factory();
            value.accept(factory);
            EntryBuilder made = factory.made;
            if (made == null) {
                throw new IllegalStateException("Builder not created yet");
            }
            define(name, adding(name, made.finish()));
        }
    }

    /** Hands out one builder for a new entry. */
    private final class Factory implements RegistryBuilderFactory {

        private @Nullable EntryBuilder made;

        private RegistryBuilder make(JsonObject data) {
            if (made != null) {
                throw new IllegalStateException("Already created a builder");
            }
            EntryBuilder builder = new EntryBuilder(shape, data);
            made = builder;
            return (RegistryBuilder) builder.builder();
        }

        @Override
        public RegistryBuilder empty() {
            return make(shape.blank());
        }

        @Override
        public RegistryBuilder copyFrom(TypedKey key) {
            JsonObject known = entries.get(key.key().asString());
            if (known == null) {
                throw new IllegalArgumentException("Key " + key + " does not exist");
            }
            return make(known.deepCopy());
        }
    }

    /** The dialog registry. Its entries go out as network data. */
    private record Dialogs(Map<String, JsonObject> entries)
            implements WritableRegistry<Dialog, DialogRegistryEntry.Builder> {

        @Override
        public void registerWith(TypedKey<Dialog> key,
                Consumer<RegistryBuilderFactory<Dialog, DialogRegistryEntry.Builder>> value) {
            String name = key.key().asString();
            refuseTaken(entries, name);
            Consumer<?> raw = value;
            Dialog made = InlineDialog.create(
                    (Consumer<RegistryBuilderFactory<Dialog, ? extends DialogRegistryEntry.Builder>>) raw);
            BootstrapHost.define(RegistryKey.DIALOG, name, Nbt.encode(DialogNbt.of(made)));
            entries.put(name, new JsonObject());
        }
    }
}
