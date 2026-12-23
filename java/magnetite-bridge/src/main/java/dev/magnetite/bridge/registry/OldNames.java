package dev.magnetite.bridge.registry;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.UncheckedIOException;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.regex.Pattern;
import org.bukkit.NamespacedKey;
import org.bukkit.attribute.Attribute;
import org.bukkit.enchantments.Enchantment;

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
            Map.entry("luck_of_the_sea", "LUCK"), Map.entry("sweeping_edge", "SWEEPING"));
    private static final Map<String, String> ENCHANTMENT_KEYS = new HashMap<>();
    private static final Map<String, Map<String, String>> CONSTANTS = constants();

    static {
        ENCHANTMENTS.forEach((key, name) -> ENCHANTMENT_KEYS.put(name, key));
    }

    private OldNames() {
    }

    // Every line holds a type and its renamed constants.
    private static Map<String, Map<String, String>> constants() {
        Map<String, Map<String, String>> out = new HashMap<>();
        try (InputStream in = Objects.requireNonNull(OldNames.class.getResourceAsStream("old-names.txt"));
                BufferedReader lines = new BufferedReader(new InputStreamReader(in, StandardCharsets.UTF_8))) {
            for (String line = lines.readLine(); line != null; line = lines.readLine()) {
                String[] parts = line.split(" ");
                Map<String, String> names = new HashMap<>();
                for (int i = 1; i < parts.length; i++) {
                    int at = parts[i].indexOf('=');
                    names.put(parts[i].substring(0, at), parts[i].substring(at + 1));
                }
                out.put(parts[0], names);
            }
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
        return out;
    }

    /** Returns the types with renamed constants under their class file names. */
    static Set<String> renamedTypes() {
        return CONSTANTS.keySet();
    }

    /** Returns the renamed constants of a type under their old names. */
    static Map<String, String> renamed(String type) {
        return CONSTANTS.getOrDefault(type, Map.of());
    }

    /** Returns the current name of a constant of a type given by its class file name. */
    public static String constant(String type, String name) {
        return switch (type) {
            case "org/bukkit/attribute/Attribute" -> attribute(name).toUpperCase(Locale.ROOT);
            case "org/bukkit/enchantments/Enchantment" -> {
                String key = ENCHANTMENT_KEYS.get(name);
                yield key == null ? name : key.toUpperCase(Locale.ROOT);
            }
            default -> renamed(type).getOrDefault(name, name);
        };
    }

    /** Returns the current name of a constant or key of a type. */
    public static String of(Class<?> type, String name) {
        if (type == Enchantment.class) {
            return enchantment(name);
        }
        if (type == Attribute.class) {
            return attribute(name);
        }
        if (!type.getName().startsWith("org.bukkit.")) {
            return name;
        }
        String now = renamed(type.getName().replace('.', '/')).get(name.toUpperCase(Locale.ROOT));
        return now == null ? name : name.equals(name.toLowerCase(Locale.ROOT)) ? now.toLowerCase(Locale.ROOT) : now;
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
