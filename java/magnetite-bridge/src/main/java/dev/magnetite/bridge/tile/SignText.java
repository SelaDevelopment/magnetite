package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.inventory.MetaText;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import net.kyori.adventure.text.Component;
import org.bukkit.DyeColor;
import org.bukkit.block.sign.Side;
import org.bukkit.block.sign.SignSide;
import org.jspecify.annotations.Nullable;

/** One side of a sign over its saved text. */
@SuppressWarnings({"deprecation", "removal"})
final class SignText implements SignSide {

    private static final String MESSAGES = "messages";
    private static final String GLOWING = "has_glowing_text";
    private static final String COLOR = "color";
    private static final int LINES = 4;

    private final TileAccess tile;
    private final Side side;

    SignText(TileAccess tile, Side side) {
        this.tile = tile;
        this.side = side;
    }

    private String key() {
        return side == Side.FRONT ? "front_text" : "back_text";
    }

    private void set(String key, Object value) {
        tile.child(key()).put(key, value);
        tile.changed();
    }

    private static void check(int index) {
        if (index < 0 || index >= LINES) {
            throw new IndexOutOfBoundsException("Line index " + index);
        }
    }

    @Override
    public List<Component> lines() {
        List<Component> out = new ArrayList<>();
        for (int i = 0; i < LINES; i++) {
            out.add(line(i));
        }
        return out;
    }

    @Override
    public Component line(int index) {
        check(index);
        return tile.peek(key()).get(MESSAGES) instanceof List<?> l && index < l.size()
                ? ComponentTags.fromTag(l.get(index)) : Component.empty();
    }

    @Override
    public void line(int index, @Nullable Component line) {
        check(index);
        List<Object> all = new ArrayList<>();
        if (tile.peek(key()).get(MESSAGES) instanceof List<?> l) {
            all.addAll(l);
        }
        while (all.size() < LINES) {
            all.add("");
        }
        all.set(index, line == null ? "" : ComponentTags.toTag(line));
        set(MESSAGES, all);
    }

    @Override
    public String[] getLines() {
        return lines().stream().map(Text::toLegacy).toArray(String[]::new);
    }

    @Override
    public String getLine(int index) {
        return Text.toLegacy(line(index));
    }

    @Override
    public void setLine(int index, @Nullable String line) {
        line(index, line == null ? null : MetaText.parse(line));
    }

    @Override
    public boolean isGlowingText() {
        return tile.peek(key()).get(GLOWING) instanceof Number n && n.intValue() != 0;
    }

    @Override
    public void setGlowingText(boolean glowing) {
        set(GLOWING, (byte) (glowing ? 1 : 0));
    }

    @Override
    public DyeColor getColor() {
        DyeColor dye = tile.peek(key()).get(COLOR) instanceof String s ? ShulkerCode.dye(s, "") : null;
        return dye == null ? DyeColor.BLACK : dye;
    }

    @Override
    public void setColor(DyeColor color) {
        set(COLOR, color.name().toLowerCase(Locale.ROOT));
    }

    @Override
    public String toString() {
        return "SignSide{" + side + "}";
    }
}
