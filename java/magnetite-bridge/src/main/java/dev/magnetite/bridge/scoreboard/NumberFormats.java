package dev.magnetite.bridge.scoreboard;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.scoreboard.numbers.FixedFormat;
import io.papermc.paper.scoreboard.numbers.NumberFormat;
import io.papermc.paper.scoreboard.numbers.StyledFormat;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.Style;
import net.kyori.adventure.text.serializer.gson.GsonComponentSerializer;
import org.jspecify.annotations.Nullable;

/** Number formats as a kind and a text. */
final class NumberFormats {

    private static final int NONE = 0;
    private static final int BLANK = 1;
    private static final int FIXED = 2;
    private static final int STYLED = 3;

    private NumberFormats() {
    }

    static void write(Wire.Writer ops, @Nullable NumberFormat format) {
        switch (format) {
            case null -> ops.i32(NONE).text("");
            case FixedFormat fixed -> ops.i32(FIXED).text(Text.toJson(fixed.component()));
            case StyledFormat styled -> ops.i32(STYLED).text(style(styled.style()));
            default -> ops.i32(BLANK).text("");
        }
    }

    static @Nullable NumberFormat read(Wire.Reader in) {
        int kind = in.i32();
        String text = in.text();
        return switch (kind) {
            case BLANK -> NumberFormat.blank();
            case FIXED -> NumberFormat.fixed(Text.fromJson(text));
            case STYLED -> {
                JsonObject json = GsonComponentSerializer.gson().serializer().fromJson(text, JsonObject.class);
                json.addProperty("text", "");
                yield NumberFormat.styled(GsonComponentSerializer.gson().deserializeFromTree(json).style());
            }
            default -> null;
        };
    }

    // The style members of an empty component.
    private static String style(Style style) {
        JsonElement json = GsonComponentSerializer.gson().serializeToTree(Component.empty().style(style));
        if (json instanceof JsonObject members) {
            members.remove("text");
            return members.toString();
        }
        return "{}";
    }
}
