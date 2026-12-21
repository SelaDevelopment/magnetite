package dev.magnetite.bridge.registry;

import com.google.gson.JsonObject;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.NamespacedKey;
import org.bukkit.inventory.meta.trim.TrimPattern;

/** An armor trim pattern defined in place outside the registry. */
@SuppressWarnings({"deprecation", "removal"})
public record InlinePattern(JsonObject data) implements TrimPattern, InlineEntry {

    @Override
    public Component description() {
        return shown();
    }

    @Override
    public String getTranslationKey() {
        return translation();
    }

    @Override
    public NamespacedKey getKey() {
        return refuseKey();
    }

    @Override
    public boolean is(TypedKey<TrimPattern> type) {
        return false;
    }

    @Override
    public boolean is(Key type) {
        return false;
    }

    @Override
    public boolean is(TagKey<TrimPattern> type) {
        return false;
    }
}
