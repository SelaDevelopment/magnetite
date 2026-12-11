package dev.magnetite.bridge.vanilla;

import com.google.gson.JsonElement;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import com.mojang.serialization.DynamicOps;
import com.mojang.serialization.JsonOps;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.ComponentSerialization;

/** Converts Minecraft text components to and from JSON text with the Minecraft codec. */
public final class Components {

    private Components() {
    }

    /** Parses JSON text, failing for text the codec rejects. */
    public static Component parse(String json) {
        JsonElement e = JsonParser.parseString(json);
        return ComponentSerialization.CODEC.parse(ops(), e).getOrThrow(JsonParseException::new);
    }

    /** Writes a component as JSON text. */
    public static String write(Component component) {
        return ComponentSerialization.CODEC.encodeStart(ops(), component).getOrThrow(JsonParseException::new).toString();
    }

    private static DynamicOps<JsonElement> ops() {
        return VanillaRuntime.registries().createSerializationContext(JsonOps.INSTANCE);
    }
}
