package dev.magnetite.bridge.tile;

import dev.magnetite.bridge.nbt.Nbt;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import org.bukkit.DyeColor;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.banner.Pattern;
import org.bukkit.block.banner.PatternType;
import org.jspecify.annotations.Nullable;

/** The Banner methods over the saved patterns, the base colour is the one of the block. */
@SuppressWarnings({"deprecation", "removal"})
final class BannerCode implements TileCode {

    private static final String PATTERNS = "patterns";
    private static final String BASE = "base";

    @Override
    public @Nullable Object call(TileAccess t, String name, Object[] a) {
        switch (name) {
            case "getBaseColor" -> {
                return t.notes().get(BASE) instanceof DyeColor set ? set : blockColor(t.path());
            }
            case "setBaseColor" -> {
                // Only the state keeps it, the block decides the colour of a placed banner.
                t.notes().put(BASE, Objects.requireNonNull(a[0], "color"));
                return null;
            }
            case "getPatterns" -> {
                return patterns(t);
            }
            case "setPatterns" -> {
                List<Pattern> all = new ArrayList<>();
                for (Object o : (List<?>) a[0]) {
                    all.add((Pattern) o);
                }
                write(t, all);
                return null;
            }
            case "addPattern" -> {
                List<Pattern> all = patterns(t);
                all.add((Pattern) a[0]);
                write(t, all);
                return null;
            }
            case "getPattern" -> {
                return patterns(t).get((Integer) a[0]);
            }
            case "removePattern" -> {
                List<Pattern> all = patterns(t);
                Pattern removed = all.remove((int) (Integer) a[0]);
                write(t, all);
                return removed;
            }
            case "setPattern" -> {
                List<Pattern> all = patterns(t);
                all.set((Integer) a[0], (Pattern) a[1]);
                write(t, all);
                return null;
            }
            case "numberOfPatterns" -> {
                return patterns(t).size();
            }
            default -> {
                return TileTypes.UNHANDLED;
            }
        }
    }

    private static DyeColor blockColor(String path) {
        DyeColor wall = ShulkerCode.dye(path, "_wall_banner");
        DyeColor standing = wall != null ? wall : ShulkerCode.dye(path, "_banner");
        return standing != null ? standing : DyeColor.WHITE;
    }

    private static List<Pattern> patterns(TileAccess t) {
        List<Pattern> out = new ArrayList<>();
        for (Object o : t.list(PATTERNS)) {
            if (o instanceof Map<?, ?> m && m.get("color") instanceof String color
                    && m.get("pattern") instanceof String id) {
                NamespacedKey key = NamespacedKey.fromString(id);
                PatternType type = key == null ? null : Registry.BANNER_PATTERN.get(key);
                DyeColor dye = ShulkerCode.dye(color, "");
                if (type != null && dye != null) {
                    out.add(new Pattern(dye, type));
                }
            }
        }
        return out;
    }

    private static void write(TileAccess t, List<Pattern> patterns) {
        List<Object> out = new ArrayList<>();
        for (Pattern p : patterns) {
            Map<String, Object> layer = Nbt.compound();
            layer.put("pattern", p.getPattern().getKey().toString());
            layer.put("color", p.getColor().name().toLowerCase(Locale.ROOT));
            out.add(layer);
        }
        t.put(PATTERNS, out.isEmpty() ? null : out);
    }
}
