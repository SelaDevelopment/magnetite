package dev.magnetite.bridge.registry;

import com.google.gson.JsonObject;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.NamespacedKey;
import org.bukkit.inventory.meta.trim.TrimMaterial;

/** An armor trim material defined in place outside the registry. */
@SuppressWarnings({"deprecation", "removal"})
public record InlineMaterial(JsonObject data) implements TrimMaterial, InlineEntry {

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
    public boolean is(TypedKey<TrimMaterial> type) {
        return false;
    }

    @Override
    public boolean is(Key type) {
        return false;
    }

    @Override
    public boolean is(TagKey<TrimMaterial> type) {
        return false;
    }
}
