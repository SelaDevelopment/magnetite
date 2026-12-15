package dev.magnetite.bridge.server;

import net.md_5.bungee.api.chat.BaseComponent;
import net.md_5.bungee.chat.ChatVersion;
import net.md_5.bungee.chat.VersionedComponentSerializer;

/** Bungee components as JSON in the current chat format, for plugins that hook Gson. */
@SuppressWarnings("deprecation")
public final class BungeeText {

    private BungeeText() {
    }

    /** Serializes components the way Paper does for modern clients. */
    public static String toJson(BaseComponent... components) {
        return VersionedComponentSerializer.forVersion(ChatVersion.V1_21_5).toString(components);
    }

    /** Reads components in the current chat format. */
    public static BaseComponent[] fromJson(String json) {
        return VersionedComponentSerializer.forVersion(ChatVersion.V1_21_5).parse(json);
    }
}
