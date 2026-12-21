package dev.magnetite.bridge.bootstrap;

import com.google.gson.JsonObject;
import dev.magnetite.bridge.dialog.DialogNbt;
import dev.magnetite.bridge.dialog.DialogReader;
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
        EventType<?, ?, ?> add = Lifecycle.handled(ADD + RegistryKey.DIALOG.key().asString());
        EventType<?, ?, ?> compose = Lifecycle.handled(COMPOSE + RegistryKey.DIALOG.key().asString());
        if (add != null || compose != null) {
            Dialogs dialogs = new Dialogs(add);
            if (add != null) {
                dialogs.change();
            }
            if (compose != null) {
                Lifecycle.fire(compose, new Composing<>(RegistryKey.DIALOG, dialogs));
            }
            changed = true;
        }
        for (String missing : List.of(ADD + RegistryKey.GAME_EVENT.key(), COMPOSE + RegistryKey.GAME_EVENT.key())) {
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
            EntryFactory factory = new EntryFactory(shape, from -> entries.get(from.asString()));
            value.accept(factory);
            define(name, adding(name, factory.finish()));
        }
    }

    /** The dialog registry. Its entries go out as network data. */
    private static final class Dialogs implements WritableRegistry<Dialog, DialogRegistryEntry.Builder> {

        private final Map<String, JsonObject> entries = BootstrapHost.entries(RegistryKey.DIALOG);
        private final @Nullable EventType<?, ?, ?> add;

        Dialogs(@Nullable EventType<?, ?, ?> add) {
            this.add = add;
        }

        // Lets the handlers of the add event change every dialog.
        private void change() {
            for (Map.Entry<String, JsonObject> entry : entries.entrySet()) {
                try {
                    DialogRegistryEntry before = DialogReader.read(entry.getValue());
                    InlineDialog after = offer(entry.getKey(), InlineDialog.edit(before));
                    if (!Nbt.same(DialogNbt.of(InlineDialog.of(before)), DialogNbt.of(after))) {
                        define(entry.getKey(), after);
                    }
                } catch (RuntimeException e) {
                    LOGGER.log(Level.SEVERE, "Could not change " + entry.getKey(), e);
                }
            }
        }

        private InlineDialog offer(String name, DialogRegistryEntry.Builder builder) {
            EventType<?, ?, ?> type = add;
            if (type != null) {
                TypedKey<Dialog> key = TypedKey.create(RegistryKey.DIALOG, name);
                Lifecycle.fire(type, new Adding<>(RegistryKey.DIALOG, key, builder));
            }
            return InlineDialog.of(builder);
        }

        private static void define(String name, InlineDialog made) {
            BootstrapHost.define(RegistryKey.DIALOG, name, Nbt.encode(DialogNbt.of(made)));
            GameData.forgetEntries();
        }

        @Override
        public void registerWith(TypedKey<Dialog> key,
                Consumer<RegistryBuilderFactory<Dialog, DialogRegistryEntry.Builder>> value) {
            String name = key.key().asString();
            refuseTaken(entries, name);
            Consumer<?> raw = value;
            define(name, offer(name, InlineDialog.fill(
                    (Consumer<RegistryBuilderFactory<Dialog, ? extends DialogRegistryEntry.Builder>>) raw)));
            entries.put(name, new JsonObject());
        }
    }
}
