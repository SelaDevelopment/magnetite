package dev.magnetite.bridge.registry;

import dev.magnetite.bridge.bootstrap.EntryShape;
import dev.magnetite.bridge.dialog.InlineDialog;
import io.papermc.paper.dialog.Dialog;
import io.papermc.paper.registry.RegistryBuilder;
import io.papermc.paper.registry.RegistryBuilderFactory;
import io.papermc.paper.registry.RegistryElement;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.data.RegistryBuilderProvider;
import io.papermc.paper.registry.data.SoundEventRegistryEntry;
import io.papermc.paper.registry.data.dialog.DialogRegistryEntry;
import io.papermc.paper.registry.holder.RegistryHolder;
import java.util.Objects;
import java.util.function.Consumer;
import net.kyori.adventure.key.Key;
import org.bukkit.Keyed;
import org.bukkit.Registry;
import org.bukkit.Sound;
import org.jspecify.annotations.Nullable;

/** The RegistryBuilderProvider service paper-api loads. */
public final class MagnetiteRegistryBuilders implements RegistryBuilderProvider {

    /** Creates the service. Called by the service loader. */
    public MagnetiteRegistryBuilders() {
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T extends RegistryElement.Inlineable<T, ?, B> & Keyed, B extends RegistryBuilder<T>> T create(
            RegistryKey<T> key, Consumer<RegistryBuilderFactory<T, ? extends B>> value) {
        if (key.equals(RegistryKey.DIALOG)) {
            return (T) InlineDialog.create(
                    (Consumer<RegistryBuilderFactory<Dialog, ? extends DialogRegistryEntry.Builder>>) (Consumer<?>) value);
        }
        if (key.equals(RegistryKey.INSTRUMENT)) {
            return (T) new InlineInstrument(EntryShape.make(key, value));
        }
        if (key.equals(RegistryKey.TRIM_MATERIAL)) {
            return (T) new InlineMaterial(EntryShape.make(key, value));
        }
        if (key.equals(RegistryKey.TRIM_PATTERN)) {
            return (T) new InlinePattern(EntryShape.make(key, value));
        }
        if (!key.equals(RegistryKey.SOUND_EVENT)) {
            throw Unimplemented.of("inline " + key.key().value() + " entries");
        }
        SoundFactory factory = new SoundFactory();
        value.accept((RegistryBuilderFactory<T, ? extends B>) (RegistryBuilderFactory<?, ?>) factory);
        return (T) factory.build();
    }

    @Override
    public <T extends RegistryElement.Buildable<T, E, ?>, E> RegistryHolder.Reference<T, E> createTransientReferenceHolder(
            TypedKey<T> key) {
        return new RegistryHolders.Transient<>(key);
    }

    // Hands out the builder an inline sound is made from.
    private static final class SoundFactory implements RegistryBuilderFactory<Sound, SoundEventRegistryEntry.Builder> {

        private @Nullable SoundBuilder builder;

        @Override
        public SoundEventRegistryEntry.Builder empty() {
            SoundBuilder made = new SoundBuilder();
            builder = made;
            return made;
        }

        @Override
        public SoundEventRegistryEntry.Builder copyFrom(TypedKey<Sound> key) {
            Sound sound = Registry.SOUND_EVENT.getOrThrow(key);
            return empty().location(sound.location()).fixedRange(sound.getFixedRange());
        }

        Sound build() {
            SoundBuilder made = builder;
            if (made == null) {
                throw new IllegalStateException("No sound builder was asked for, call empty or copyFrom");
            }
            return new InlineSound(made.location(), made.fixedRange);
        }
    }

    // The location and range of an inline sound while a plugin sets them.
    private static final class SoundBuilder implements SoundEventRegistryEntry.Builder {

        private @Nullable Key location;
        private @Nullable Float fixedRange;

        @Override
        public Key location() {
            Key known = location;
            if (known == null) {
                throw new IllegalStateException("A sound event needs a location");
            }
            return known;
        }

        @Override
        public @Nullable Float fixedRange() {
            return fixedRange;
        }

        @Override
        public SoundEventRegistryEntry.Builder location(Key location) {
            this.location = Objects.requireNonNull(location, "location");
            return this;
        }

        @Override
        public SoundEventRegistryEntry.Builder fixedRange(@Nullable Float fixedRange) {
            this.fixedRange = fixedRange;
            return this;
        }
    }
}
