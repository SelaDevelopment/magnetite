package dev.magnetite.bridge.registry;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.regex.Pattern;
import org.bukkit.NamespacedKey;

/** Names that registry entries had in older versions. */
public final class OldNames {

    private static final String MINECRAFT = NamespacedKey.MINECRAFT + ":";
    private static final Pattern ATTRIBUTE_GROUP = Pattern.compile("^(generic|player|zombie)[._]");
    private static final Map<String, String> ENCHANTMENTS = Map.ofEntries(
            Map.entry("protection", "PROTECTION_ENVIRONMENTAL"), Map.entry("fire_protection", "PROTECTION_FIRE"),
            Map.entry("feather_falling", "PROTECTION_FALL"), Map.entry("blast_protection", "PROTECTION_EXPLOSIONS"),
            Map.entry("projectile_protection", "PROTECTION_PROJECTILE"), Map.entry("respiration", "OXYGEN"),
            Map.entry("aqua_affinity", "WATER_WORKER"), Map.entry("sharpness", "DAMAGE_ALL"),
            Map.entry("smite", "DAMAGE_UNDEAD"), Map.entry("bane_of_arthropods", "DAMAGE_ARTHROPODS"),
            Map.entry("looting", "LOOT_BONUS_MOBS"), Map.entry("efficiency", "DIG_SPEED"),
            Map.entry("unbreaking", "DURABILITY"), Map.entry("fortune", "LOOT_BONUS_BLOCKS"),
            Map.entry("power", "ARROW_DAMAGE"), Map.entry("punch", "ARROW_KNOCKBACK"),
            Map.entry("flame", "ARROW_FIRE"), Map.entry("infinity", "ARROW_INFINITE"),
            Map.entry("luck_of_the_sea", "LUCK"));
    private static final Map<String, String> ENCHANTMENT_KEYS = new HashMap<>();

    static {
        ENCHANTMENTS.forEach((key, name) -> ENCHANTMENT_KEYS.put(name, key));
    }

    private OldNames() {
    }

    /** Returns the older name of a Minecraft enchantment. */
    static String ofEnchantment(String key) {
        return ENCHANTMENTS.getOrDefault(key, key.toUpperCase(Locale.ROOT));
    }

    /** Returns the key of an enchantment from any of its names. */
    public static String enchantment(String name) {
        return ENCHANTMENT_KEYS.getOrDefault(name.toUpperCase(Locale.ROOT), name.toLowerCase(Locale.ROOT));
    }

    /** Returns the key of an attribute from any of its names. */
    public static String attribute(String name) {
        String lower = name.toLowerCase(Locale.ROOT);
        String plain = lower.startsWith(MINECRAFT) ? lower.substring(MINECRAFT.length()) : lower;
        return ATTRIBUTE_GROUP.matcher(plain).replaceFirst("");
    }

    /** Returns the current key of an item that a data version saved. */
    public static String item(String name, int version) {
        JsonElement steps = EntryData.of("renames", NamespacedKey.minecraft("item")).get(name);
        if (steps != null) {
            for (JsonElement step : steps.getAsJsonArray()) {
                JsonArray parts = step.getAsJsonArray();
                if (version < parts.get(0).getAsInt()) {
                    return parts.get(1).getAsString();
                }
            }
        }
        return name;
    }
}
