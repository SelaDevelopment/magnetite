package dev.magnetite.bridge.registry;

import com.google.gson.JsonObject;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.tag.TagKey;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.jspecify.annotations.Nullable;

/** A goat horn instrument defined in place outside the registry. */
@SuppressWarnings({"deprecation", "removal"})
public final class InlineInstrument extends MusicInstrument implements InlineEntry {

    private final JsonObject data;

    /** Wraps the fields of an instrument. */
    public InlineInstrument(JsonObject data) {
        this.data = data;
    }

    @Override
    public JsonObject data() {
        return data;
    }

    @Override
    public float getDuration() {
        return data.get("use_duration").getAsFloat();
    }

    @Override
    public float getRange() {
        return data.get("range").getAsFloat();
    }

    @Override
    public Component description() {
        return shown();
    }

    @Override
    public Sound getSound() {
        return ProxyFacts.sound(data.get("sound_event"));
    }

    @Override
    public String translationKey() {
        return translation();
    }

    @Override
    public NamespacedKey getKey() {
        return refuseKey();
    }

    @Override
    public boolean is(TypedKey<MusicInstrument> type) {
        return false;
    }

    @Override
    public boolean is(Key type) {
        return false;
    }

    @Override
    public boolean is(TagKey<MusicInstrument> type) {
        return false;
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof InlineInstrument o && data.equals(o.data);
    }

    @Override
    public int hashCode() {
        return data.hashCode();
    }

    @Override
    public String toString() {
        return "InlineInstrument" + data;
    }
}
