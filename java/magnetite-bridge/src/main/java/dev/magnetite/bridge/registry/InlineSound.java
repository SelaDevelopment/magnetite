package dev.magnetite.bridge.registry;

import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Locale;
import net.kyori.adventure.key.Key;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.jspecify.annotations.Nullable;

/** A sound event defined in place outside the registry, by the sound it plays and an optional fixed range. */
@SuppressWarnings({"deprecation", "removal"})
public record InlineSound(Key location, @Nullable Float fixedRange) implements Sound {

    @Override
    public @Nullable Float getFixedRange() {
        return fixedRange;
    }

    // Like on Paper, a sound outside the registry has no key of its own.
    @Override
    public NamespacedKey getKey() {
        throw new IllegalStateException("The inline sound " + location.asString() + " is not registered");
    }

    @Override
    public boolean is(TypedKey<Sound> type) {
        return false;
    }

    @Override
    public boolean is(Key type) {
        return false;
    }

    @Override
    public boolean is(TagKey<Sound> type) {
        return false;
    }

    @Override
    public String name() {
        return location.value().toUpperCase(Locale.ROOT).replace('.', '_').replace('/', '_');
    }

    @Override
    public int ordinal() {
        return -1;
    }

    @Override
    public int compareTo(Sound other) {
        return Integer.compare(-1, KeyedProxy.ordinalOf(other));
    }
}
