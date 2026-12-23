package dev.magnetite.bridge.server;

import java.util.Locale;
import java.util.regex.Pattern;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TextReplacementConfig;
import net.kyori.adventure.text.event.ClickEvent;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;

/** Component conversions used at the bridge boundary. */
public final class Text {

    // Web links in legacy messages.
    private static final Pattern LINK = Pattern.compile(
            "(?:https?://)?[-\\w_.]{2,}\\.[a-z]{2,4}.*?(?=[.?!,;:]?(?:\\s|$))", Pattern.CASE_INSENSITIVE);
    private static final TextReplacementConfig LINKS = TextReplacementConfig.builder()
            .match(LINK)
            .replacement(link -> {
                String url = link.content();
                String lower = url.toLowerCase(Locale.ROOT);
                if (!lower.startsWith("http://") && !lower.startsWith("https://")) {
                    url = "http://" + url;
                }
                try {
                    return link.clickEvent(ClickEvent.openUrl(url));
                } catch (IllegalArgumentException e) {
                    // Text that only looks like a link stays plain instead of failing the message.
                    return link;
                }
            })
            .build();

    private Text() {
    }

    /** Parses a legacy message the way CraftBukkit sends one. */
    public static Component fromLegacyMessage(String legacy) {
        Component c = fromLegacy(legacy);
        return legacy.indexOf('.') < 0 ? c : c.replaceText(LINKS);
    }

    // Texts many players get at once are read and written once.
    private static final LastUsed<String, Component> LEGACY =
            new LastUsed<>(LegacyComponentSerializer.legacySection()::deserialize);
    private static final LastUsed<Component, String> JSON =
            new LastUsed<>(GsonComponentSerializer.gson()::serialize);

    /** Parses legacy section sign text. */
    public static Component fromLegacy(String legacy) {
        return LEGACY.get(legacy);
    }

    /** Renders a component as legacy section sign text. */
    public static String toLegacy(Component component) {
        return HEX.serialize(component);
    }

    /** Parses a JSON component. */
    public static Component fromJson(String json) {
        return GsonComponentSerializer.gson().deserialize(json);
    }

    /** Renders a component as the JSON text Rust expects. */
    public static String toJson(Component component) {
        return JSON.get(component);
    }

    /** Renders a component as plain text. */
    public static String toPlain(Component component) {
        return PlainTextComponentSerializer.plainText().serialize(component);
    }

    // Section sign codes with hex colors.
    private static final LegacyComponentSerializer HEX = LegacyComponentSerializer.builder()
            .character(LegacyComponentSerializer.SECTION_CHAR)
            .hexColors()
            .useUnusualXRepeatedCharacterHexFormat()
            .build();

    /** Renders a component for the console. */
    public static String toConsole(Component component) {
        return HEX.serialize(component);
    }
}
