package dev.magnetite.bridge.registry;

import com.google.gson.JsonObject;
import java.util.Objects;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import org.bukkit.NamespacedKey;

/** An entry defined in place with the fields of its data file. */
public sealed interface InlineEntry permits InlineInstrument, InlineMaterial, InlinePattern {

    /** The fields of the entry. */
    JsonObject data();

    /** The text players see. */
    default Component shown() {
        return Objects.requireNonNull(ProxyFacts.text(data(), "description"), "description");
    }

    /** The translation key of the text players see. */
    default String translation() {
        if (shown() instanceof TranslatableComponent text) {
            return text.key();
        }
        throw new UnsupportedOperationException("Description isn't translatable!");
    }

    /** An entry outside the registry has no key of its own. */
    default NamespacedKey refuseKey() {
        throw new IllegalStateException(
                "Cannot get key for this registry item, because it is not registered.");
    }
}
