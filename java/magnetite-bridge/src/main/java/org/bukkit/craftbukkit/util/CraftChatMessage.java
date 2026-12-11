// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.util;

import com.google.gson.JsonParseException;
import dev.magnetite.bridge.vanilla.Components;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.network.chat.Component;
import org.jspecify.annotations.Nullable;

/** Converts between legacy text, JSON text and the Minecraft components. */
public final class CraftChatMessage {

    private CraftChatMessage() {
    }

    /** Parses legacy section sign text, one component per line. */
    public static Component[] fromString(@Nullable String message) {
        return fromString(message, false);
    }

    /** Parses legacy section sign text. */
    public static Component[] fromString(@Nullable String message, boolean keepNewlines) {
        if (message == null) {
            return new Component[0];
        }
        if (keepNewlines) {
            return new Component[] {legacy(message)};
        }
        List<Component> lines = new ArrayList<>();
        for (String line : message.split("\n", -1)) {
            lines.add(legacy(line));
        }
        return lines.toArray(new Component[0]);
    }

    /** Parses legacy text into one component. */
    public static @Nullable Component fromStringOrNull(@Nullable String message) {
        return message == null || message.isEmpty() ? null : fromString(message)[0];
    }

    /** Parses legacy text into one component. */
    public static Component fromStringOrEmpty(@Nullable String message) {
        return fromStringOrEmpty(message, false);
    }

    /** Parses legacy text into one component. */
    public static Component fromStringOrEmpty(@Nullable String message, boolean keepNewlines) {
        return message == null || message.isEmpty() ? Component.empty() : fromString(message, keepNewlines)[0];
    }

    /** Parses JSON text. */
    public static Component fromJSON(String json) {
        return Components.parse(json);
    }

    /** Parses JSON text. */
    public static @Nullable Component fromJSONOrNull(@Nullable String json) {
        if (json == null) {
            return null;
        }
        try {
            return fromJSON(json);
        } catch (JsonParseException | IllegalStateException e) {
            return null;
        }
    }

    /** Parses JSON text, or legacy text when it is not JSON. */
    public static @Nullable Component fromJSONOrString(@Nullable String message) {
        return fromJSONOrString(message, false);
    }

    /** Parses JSON text, or legacy text when it is not JSON. */
    public static @Nullable Component fromJSONOrString(@Nullable String message, boolean keepNewlines) {
        if (message == null) {
            return null;
        }
        Component json = message.startsWith("{") || message.startsWith("[") || message.startsWith("\"")
            ? fromJSONOrNull(message)
            : null;
        return json != null ? json : fromStringOrEmpty(message, keepNewlines);
    }

    /** Writes a component as JSON text. */
    public static String toJSON(Component component) {
        return Components.write(component);
    }

    /** Writes a component as JSON text. */
    public static @Nullable String toJSONOrNull(@Nullable Component component) {
        return component == null ? null : toJSON(component);
    }

    /** Renders a component as legacy section sign text. */
    public static String fromComponent(@Nullable Component component) {
        return component == null ? "" : Text.toLegacy(Text.fromJson(toJSON(component)));
    }

    /** Turns legacy text into JSON text. */
    public static @Nullable String fromStringToJSON(@Nullable String message) {
        Component c = fromStringOrNull(message);
        return c == null ? null : toJSON(c);
    }

    private static Component legacy(String text) {
        return Components.parse(Text.toJson(Text.fromLegacyMessage(text)));
    }
}
