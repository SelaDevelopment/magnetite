package dev.magnetite.bridge.inventory;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParseException;
import com.google.gson.JsonParser;
import dev.magnetite.bridge.server.BungeeText;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TextComponent;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.Style;
import net.kyori.adventure.text.format.TextColor;
import net.kyori.adventure.text.format.TextDecoration;
import net.md_5.bungee.api.chat.BaseComponent;
import org.jspecify.annotations.Nullable;

/** Converts the texts of item meta. */
@SuppressWarnings("deprecation")
public final class MetaText {

    private static final char SECTION = '§';
    private static final int HEX_LENGTH = 14;
    private static final List<NamedTextColor> COLORS = List.of(NamedTextColor.BLACK, NamedTextColor.DARK_BLUE,
            NamedTextColor.DARK_GREEN, NamedTextColor.DARK_AQUA, NamedTextColor.DARK_RED, NamedTextColor.DARK_PURPLE,
            NamedTextColor.GOLD, NamedTextColor.GRAY, NamedTextColor.DARK_GRAY, NamedTextColor.BLUE,
            NamedTextColor.GREEN, NamedTextColor.AQUA, NamedTextColor.RED, NamedTextColor.LIGHT_PURPLE,
            NamedTextColor.YELLOW, NamedTextColor.WHITE);
    private static final Map<Character, TextDecoration> DECORATIONS = Map.of('k', TextDecoration.OBFUSCATED,
            'l', TextDecoration.BOLD, 'm', TextDecoration.STRIKETHROUGH, 'n', TextDecoration.UNDERLINED,
            'o', TextDecoration.ITALIC);
    private static final List<String> STYLE = List.of("extra", "color", "shadow_color", "bold", "italic", "underlined",
            "strikethrough", "obfuscated", "click_event", "hover_event", "insertion", "font");
    private static final Style RESET = Style.style().decoration(TextDecoration.BOLD, false)
            .decoration(TextDecoration.ITALIC, false).decoration(TextDecoration.UNDERLINED, false)
            .decoration(TextDecoration.STRIKETHROUGH, false).decoration(TextDecoration.OBFUSCATED, false).build();

    private MetaText() {
    }

    /** Parses text with section sign codes into parts of their own style. */
    public static Component parse(@Nullable String legacy) {
        if (legacy == null || legacy.isEmpty()) {
            return Component.empty();
        }
        TextComponent.Builder out = Component.text();
        StringBuilder part = new StringBuilder();
        Style style = Style.empty();
        int i = 0;
        while (i < legacy.length()) {
            int used = codeLength(legacy, i);
            if (used == 0) {
                part.append(legacy.charAt(i));
                i++;
                continue;
            }
            add(out, part, style);
            style = styled(style, legacy.substring(i, i + used));
            i += used;
        }
        add(out, part, style);
        return out.build();
    }

    private static void add(TextComponent.Builder out, StringBuilder part, Style style) {
        if (!part.isEmpty()) {
            out.append(Component.text(part.toString(), style));
            part.setLength(0);
        }
    }

    // The length of the code at a position or zero.
    private static int codeLength(String text, int at) {
        if (text.charAt(at) != SECTION || at + 1 >= text.length()) {
            return 0;
        }
        char code = Character.toLowerCase(text.charAt(at + 1));
        if (code == 'x') {
            return at + HEX_LENGTH <= text.length() && hex(text.substring(at, at + HEX_LENGTH)) != null
                    ? HEX_LENGTH : 2;
        }
        return Character.digit(code, 16) >= 0 || code == 'r' || DECORATIONS.containsKey(code) ? 2 : 0;
    }

    private static Style styled(Style style, String code) {
        char name = Character.toLowerCase(code.charAt(1));
        if (DECORATIONS.containsKey(name)) {
            return style.decorate(DECORATIONS.get(name));
        }
        if (code.length() == HEX_LENGTH) {
            return RESET.color(hex(code));
        }
        int color = Character.digit(name, 16);
        return color >= 0 ? RESET.color(COLORS.get(color)) : name == 'r' ? RESET : style;
    }

    private static @Nullable TextColor hex(String code) {
        StringBuilder digits = new StringBuilder("#");
        for (int i = 2; i < code.length(); i += 2) {
            if (code.charAt(i) != SECTION) {
                return null;
            }
            digits.append(code.charAt(i + 1));
        }
        return TextColor.fromHexString(digits.toString());
    }

    /** Parses the lines of a text. */
    static List<Component> parse(List<?> lines) {
        List<Component> out = new ArrayList<>();
        lines.forEach(line -> out.add(parse((String) line)));
        return out;
    }

    /** Writes a text with section sign codes. */
    static String legacy(@Nullable Component text) {
        return text == null ? "" : Text.toLegacy(text);
    }

    /** Converts a text to the older chat components. */
    static BaseComponent[] bungee(@Nullable Component text) {
        return text == null ? new BaseComponent[0] : BungeeText.fromJson(Text.toJson(text));
    }

    /** Converts older chat components to a text. */
    static Component adventure(BaseComponent[] text) {
        return Text.fromJson(BungeeText.toJson(text));
    }

    /** Writes a text for a configuration file. */
    static String json(Component text) {
        return ordered(JsonParser.parseString(Text.toJson(text))).toString();
    }

    // Puts the content before the parts and the style.
    private static JsonElement ordered(JsonElement text) {
        if (text instanceof JsonArray list) {
            JsonArray out = new JsonArray();
            list.forEach(part -> out.add(ordered(part)));
            return out;
        }
        if (!(text instanceof JsonObject held)) {
            return text;
        }
        JsonObject out = new JsonObject();
        held.entrySet().stream().filter(e -> !STYLE.contains(e.getKey()))
                .forEach(e -> out.add(e.getKey(), ordered(e.getValue())));
        STYLE.stream().filter(held::has).forEach(name -> out.add(name, ordered(held.get(name))));
        return out;
    }

    /** Reads a saved text that may be plain. */
    static Component saved(String saved) {
        if (saved.startsWith("{") || saved.startsWith("[") || saved.startsWith("\"")) {
            try {
                return Text.fromJson(saved);
            } catch (JsonParseException | IllegalStateException plain) {
                return Component.text(saved);
            }
        }
        return Component.text(saved);
    }
}
