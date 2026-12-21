package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.bootstrap.EntryShape;
import dev.magnetite.bridge.dialog.InlineDialog;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.RegistryElement;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.RegistryBuilderProvider;
import io.papermc.paper.registry.data.SoundEventRegistryEntry;
import io.papermc.paper.registry.holder.RegistryHolder;
import io.papermc.paper.registry.set.RegistryHolderSet;
import io.papermc.paper.registry.set.RegistryHolderSetBuilder;
import io.papermc.paper.registry.set.RegistrySetProvider;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.function.Consumer;
import net.kyori.adventure.key.Key;
import org.bukkit.Keyed;
import org.bukkit.Sound;
import org.jspecify.annotations.Nullable;

/** Registry holders and holder sets. */
public final class RegistryHolders implements RegistrySetProvider {

    /** Creates the service. Called by the service loader. */
    public RegistryHolders() {
    }

    @Override
    public <T extends Keyed & RegistryElement.Inlineable<T, E, B>, E, B extends RegistryBuilder<T>>
            RegistryHolderSetBuilder<T, E, B> registryHolderSetBuilder(RegistryKey<T> registryKey) {
        return new SetBuilder<>(registryKey);
    }

    /** A holder of an entry that a key names. */
    public static <T extends Keyed & RegistryElement.Buildable<T, E, ?>, E> RegistryHolder.Reference<T, E> reference(
            TypedKey<T> key) {
        return new Bound<>(key);
    }

    /** A holder of an entry made in place. */
    public static <T extends RegistryElement.Buildable<T, E, ?>, E> RegistryHolder.Inlined<T, E> inlined(
            RegistryKey<T> registryKey, T value) {
        return new Inline<>(registryKey, value);
    }

    /** A holder of a key only. */
    record Transient<T extends RegistryElement.Buildable<T, E, ?>, E>(TypedKey<T> key)
            implements RegistryHolder.Reference<T, E> {

        @Override
        public RegistryKey<T> registryKey() {
            return key.registryKey();
        }

        @Override
        public T value() {
            throw new IllegalStateException("Holder for " + key + " is not bound");
        }

        @Override
        public E entry() {
            throw new IllegalStateException("Holder for " + key + " is not bound");
        }

        // Equality is based only on the referenced key.
        @Override
        public boolean equals(@Nullable Object o) {
            return this == o || o instanceof RegistryHolder.Reference<?, ?> other && key.equals(other.key());
        }

        @Override
        public int hashCode() {
            return key.hashCode();
        }
    }

    /** A holder of a registered entry. */
    record Bound<T extends Keyed & RegistryElement.Buildable<T, E, ?>, E>(TypedKey<T> key)
            implements RegistryHolder.Reference<T, E> {

        @Override
        public RegistryKey<T> registryKey() {
            return key.registryKey();
        }

        @Override
        public T value() {
            return RegistryAccess.registryAccess().getRegistry(key.registryKey()).getOrThrow(key);
        }

        @Override
        public E entry() {
            return entryOf(key.registryKey(), value());
        }

        @Override
        public boolean equals(@Nullable Object o) {
            return this == o || o instanceof RegistryHolder.Reference<?, ?> other && key.equals(other.key());
        }

        @Override
        public int hashCode() {
            return key.hashCode();
        }
    }

    /** A holder of an entry made in place. */
    record Inline<T extends RegistryElement.Buildable<T, E, ?>, E>(RegistryKey<T> registryKey, T value)
            implements RegistryHolder.Inlined<T, E> {

        @Override
        public E entry() {
            return entryOf(registryKey, value);
        }
    }

    /** The entry data of a sound. Inline dialogs are their own data. */
    private record SoundEntry(Key location, @Nullable Float fixedRange) implements SoundEventRegistryEntry {
    }

    @SuppressWarnings("unchecked")
    private static <T, E> E entryOf(RegistryKey<T> registryKey, T value) {
        if (value instanceof Sound sound) {
            return (E) new SoundEntry(sound.location(), sound.getFixedRange());
        }
        if (value instanceof InlineDialog dialog) {
            return (E) dialog;
        }
        Object entry = value instanceof InlineEntry inline ? EntryShape.view(registryKey, inline.data())
                : value instanceof Keyed keyed ? EntryShape.view(registryKey, keyed.getKey()) : null;
        if (entry != null) {
            return (E) entry;
        }
        throw Unimplemented.of(registryKey.key().value() + " entry data");
    }

    private static final class SetBuilder<T extends Keyed & RegistryElement.Inlineable<T, E, B>, E,
            B extends RegistryBuilder<T>> implements RegistryHolderSetBuilder<T, E, B> {

        private final RegistryKey<T> registryKey;
        private final List<RegistryHolder<T, E>> holders = new ArrayList<>();

        SetBuilder(RegistryKey<T> registryKey) {
            this.registryKey = registryKey;
        }

        @Override
        public RegistryHolderSetBuilder<T, E, B> add(T value) {
            // A registered value becomes a reference.
            if (value instanceof InlineSound || value instanceof InlineDialog || value instanceof InlineEntry) {
                holders.add(new Inline<>(registryKey, value));
            } else {
                holders.add(new Bound<>(TypedKey.create(registryKey, value.getKey())));
            }
            return this;
        }

        @Override
        public RegistryHolderSetBuilder<T, E, B> add(TypedKey<T> key) {
            holders.add(new Bound<>(key));
            return this;
        }

        @Override
        public RegistryHolderSetBuilder<T, E, B> add(Consumer<RegistryBuilderFactory<T, ? extends B>> value) {
            holders.add(new Inline<>(registryKey, RegistryBuilderProvider.instance().create(registryKey, value)));
            return this;
        }

        @Override
        public RegistryHolderSet<T, E> build() {
            return new HolderSet<>(registryKey, List.copyOf(holders));
        }
    }

    private record HolderSet<T extends RegistryElement.Buildable<T, E, ?>, E>(RegistryKey<T> registryKey,
            Collection<RegistryHolder<T, E>> holders) implements RegistryHolderSet<T, E> {

        @Override
        public int size() {
            return holders.size();
        }
    }
}
