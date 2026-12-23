package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.world.LegacyData;
import java.util.Arrays;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.regex.Pattern;
import org.bukkit.Material;
import org.jspecify.annotations.Nullable;

/** The numbered materials that plugins without an api-version work with. */
@SuppressWarnings({"deprecation", "removal"})
public final class OldMaterials {

    private static final Material[] NUMBERED =
            Arrays.stream(Material.values()).filter(Material::isLegacy).toArray(Material[]::new);
    private static final Map<Integer, Material> IDS = new HashMap<>();
    private static final int FIRST = NUMBERED[0].ordinal();
    private static final Pattern NUMBER = Pattern.compile("\\d{1,5}");

    static {
        for (Material material : NUMBERED) {
            IDS.put(material.getId(), material);
        }
    }

    private OldMaterials() {
    }

    /** Returns every numbered material. */
    public static Material[] values() {
        return NUMBERED.clone();
    }

    /** Returns the constant of any enum with numbered materials. */
    public static <E extends Enum<E>> E any(Class<E> type, String name) {
        return type.equals(Material.class) ? type.cast(valueOf(name)) : OldConstants.any(type, name);
    }

    /** Returns a numbered material. */
    public static Material valueOf(String name) {
        return Material.valueOf(numbered(name));
    }

    /** Returns the name a numbered material has now. */
    static String numbered(String name) {
        return name.startsWith(Material.LEGACY_PREFIX) ? name : Material.LEGACY_PREFIX + name;
    }

    /** Returns the numbered material with a name. */
    public static @Nullable Material getMaterial(@Nullable String name) {
        return name == null ? null : Material.getMaterial(numbered(name));
    }

    /** Returns the material with a number. */
    public static @Nullable Material getMaterial(int id) {
        return IDS.get(id);
    }

    /** Returns the numbered material that fits a name or a number. */
    public static @Nullable Material matchMaterial(String name) {
        Material numbered = NUMBER.matcher(name).matches() ? getMaterial(Integer.parseInt(name)) : null;
        if (numbered != null) {
            return numbered;
        }
        String plain = name.toUpperCase(Locale.ROOT);
        plain = plain.startsWith("MINECRAFT:") ? plain.substring(plain.indexOf(':') + 1) : plain;
        return getMaterial(plain.replaceAll("\\s+", "_").replaceAll("\\W", ""));
    }

    /** Returns the material a new item or block data gets for a number. */
    public static Material ofNumber(int id) {
        return IDS.getOrDefault(id, Material.LEGACY_AIR);
    }

    /** Returns the place of a material among the numbered ones. */
    static int place(Material material) {
        return LegacyData.legacyOf(material).ordinal() - FIRST;
    }

    /** Returns the numbered material of an item. */
    public static @Nullable Material oldItem(@Nullable Material material) {
        return material == null ? null : LegacyData.legacyItem(material);
    }

    /** Returns the numbered material of a block. */
    public static @Nullable Material oldBlock(@Nullable Material material) {
        return material == null ? null : LegacyData.legacyOf(material);
    }

    /** Returns the current material of an item. */
    public static @Nullable Material item(@Nullable Material material) {
        return material == null || !material.isLegacy() ? material : LegacyData.modern(material, (byte) 0, true);
    }

    /** Returns the current material of a block. */
    public static @Nullable Material block(@Nullable Material material) {
        return material == null || !material.isLegacy() ? material : LegacyData.modern(material, (byte) 0, false);
    }

    /** Returns every current material that a set of materials or block numbers stands for. */
    static @Nullable Set<Material> all(@Nullable Iterable<?> given) {
        if (given == null) {
            return null;
        }
        Set<Material> out = EnumSet.noneOf(Material.class);
        for (Object one : given) {
            Material material = switch (one) {
                case Material known -> known;
                case Number id -> getMaterial(id.intValue() & 0xFF);
                case null, default -> null;
            };
            if (material != null && material.isLegacy()) {
                out.addAll(LegacyData.family(material));
            } else if (material != null) {
                out.add(material);
            }
        }
        return out;
    }
}
