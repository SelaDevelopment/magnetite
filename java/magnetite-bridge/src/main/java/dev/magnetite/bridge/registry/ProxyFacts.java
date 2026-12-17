package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import dev.magnetite.bridge.server.Text;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.world.Timeline;
import java.util.Locale;
import java.util.Map;
import java.util.OptionalInt;
import net.kyori.adventure.text.Component;
import org.bukkit.Art;
import org.bukkit.JukeboxSong;
import org.bukkit.NamespacedKey;
import org.bukkit.Sound;
import org.bukkit.attribute.Attribute;
import org.bukkit.block.banner.PatternType;
import org.bukkit.block.data.BlockData;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Villager;
import org.bukkit.inventory.meta.trim.TrimMaterial;
import org.bukkit.inventory.meta.trim.TrimPattern;
import org.bukkit.map.MapCursor;
import org.jspecify.annotations.Nullable;

/** Answers of the proxy registry entries that come from their data. */
final class ProxyFacts {

    /** The answer for a getter that has no data here. */
    static final Object UNKNOWN = new Object();

    private static final String POI = "point_of_interest_type";

    // The short pattern names old banner items and plugins use.
    private static final Map<String, String> PATTERN_CODES = Map.ofEntries(Map.entry("base", "b"),
            Map.entry("square_bottom_left", "bl"), Map.entry("square_bottom_right", "br"),
            Map.entry("square_top_left", "tl"), Map.entry("square_top_right", "tr"),
            Map.entry("stripe_bottom", "bs"), Map.entry("stripe_top", "ts"), Map.entry("stripe_left", "ls"),
            Map.entry("stripe_right", "rs"), Map.entry("stripe_center", "cs"), Map.entry("stripe_middle", "ms"),
            Map.entry("stripe_downright", "drs"), Map.entry("stripe_downleft", "dls"),
            Map.entry("small_stripes", "ss"), Map.entry("cross", "cr"), Map.entry("straight_cross", "sc"),
            Map.entry("triangle_bottom", "bt"), Map.entry("triangle_top", "tt"),
            Map.entry("triangles_bottom", "bts"), Map.entry("triangles_top", "tts"),
            Map.entry("diagonal_left", "ld"), Map.entry("diagonal_up_right", "rd"),
            Map.entry("diagonal_up_left", "lud"), Map.entry("diagonal_right", "rud"), Map.entry("circle", "mc"),
            Map.entry("rhombus", "mr"), Map.entry("half_vertical", "vh"), Map.entry("half_horizontal", "hh"),
            Map.entry("half_vertical_right", "vhr"), Map.entry("half_horizontal_bottom", "hhb"),
            Map.entry("border", "bo"), Map.entry("curly_border", "cbo"), Map.entry("gradient", "gra"),
            Map.entry("gradient_up", "gru"), Map.entry("bricks", "bri"), Map.entry("globe", "glb"),
            Map.entry("creeper", "cre"), Map.entry("skull", "sku"), Map.entry("flower", "flo"),
            Map.entry("mojang", "moj"), Map.entry("piglin", "pig"), Map.entry("flow", "flw"),
            Map.entry("guster", "gus"));

    private ProxyFacts() {
    }

    /** Answers a getter without arguments. */
    static @Nullable Object answer(Class<?> type, NamespacedKey key, String method) {
        if (type == Sound.class) {
            return method.equals("name") ? key.getKey().toUpperCase(Locale.ROOT) : UNKNOWN;
        }
        if (type == Attribute.class) {
            return attribute(key, method);
        }
        if (type == PatternType.class && method.equals("getIdentifier")) {
            return PATTERN_CODES.getOrDefault(key.getKey(), key.toString());
        }
        if (type == JukeboxSong.class) {
            return song(key, method);
        }
        if (type == MapCursor.Type.class && method.equals("getValue")) {
            return (byte) GameData.get().indexOf("minecraft:map_decoration_type", key);
        }
        if (type == Art.class) {
            return painting(key, method);
        }
        if (method.equals("hasOccupants")) {
            JsonElement tickets = EntryData.of(POI, key).get("max_tickets");
            return tickets != null && tickets.getAsInt() > 0;
        }
        if (type == Timeline.class) {
            return timeline(key, method);
        }
        if (type == TrimMaterial.class && method.equals("description")) {
            return text(EntryData.of("trim_material", key), "description");
        }
        if (type == TrimPattern.class && method.equals("description")) {
            return text(EntryData.of("trim_pattern", key), "description");
        }
        if (type == Villager.Profession.class && method.equals("translationKey")) {
            return "entity." + key.getNamespace() + ".villager." + key.getKey();
        }
        if (type == DamageType.class) {
            if (method.equals("getTranslationKey")) {
                JsonElement message = EntryData.of("damage_type", key).get("message_id");
                return message == null ? UNKNOWN : message.getAsString();
            }
            Object answer = DamageTypeFacts.answer(key, method);
            return answer == null ? UNKNOWN : answer;
        }
        return UNKNOWN;
    }

    /** True when a block in this state is a point of interest of a type. */
    static boolean isPoint(NamespacedKey key, BlockData block) {
        JsonElement states = EntryData.of(POI, key).get("states");
        return states != null && states.getAsJsonArray().contains(new JsonPrimitive(StateBlockData.stateOf(block)));
    }

    private static Object attribute(NamespacedKey key, String method) {
        JsonObject data = EntryData.of("attribute", key);
        if (data.isEmpty()) {
            return UNKNOWN;
        }
        return switch (method) {
            case "getDefaultValue" -> data.get("default").getAsDouble();
            case "getSentiment" -> Attribute.Sentiment.valueOf(data.get("sentiment").getAsString());
            case "translationKey", "getTranslationKey" -> data.get("translation_key").getAsString();
            default -> UNKNOWN;
        };
    }

    private static @Nullable Object song(NamespacedKey key, String method) {
        JsonObject data = EntryData.of("jukebox_song", key);
        if (data.isEmpty()) {
            return UNKNOWN;
        }
        return switch (method) {
            case "getComparatorOutput" -> data.get("comparator_output").getAsInt();
            case "getLengthInSeconds" -> data.get("length_in_seconds").getAsFloat();
            case "getDescription" -> text(data, "description");
            case "getSound" -> sound(data.get("sound_event"));
            default -> UNKNOWN;
        };
    }

    private static @Nullable Object painting(NamespacedKey key, String method) {
        if (method.equals("getId")) {
            return GameData.get().indexOf("minecraft:painting_variant", key);
        }
        JsonObject data = EntryData.of("painting_variant", key);
        if (data.isEmpty()) {
            return UNKNOWN;
        }
        return switch (method) {
            case "getBlockWidth" -> data.get("width").getAsInt();
            case "getBlockHeight" -> data.get("height").getAsInt();
            case "title" -> text(data, "title");
            case "author" -> text(data, "author");
            case "assetId" -> NamespacedKey.fromString(data.get("asset_id").getAsString());
            default -> UNKNOWN;
        };
    }

    private static @Nullable Object timeline(NamespacedKey key, String method) {
        JsonObject data = EntryData.of("timeline", key);
        if (method.equals("clock")) {
            JsonElement clock = data.get("clock");
            NamespacedKey name = clock == null ? null : NamespacedKey.fromString(clock.getAsString());
            return name == null ? UNKNOWN
                    : RegistryAccess.registryAccess().getRegistry(RegistryKey.WORLD_CLOCK).get(name);
        }
        if (method.equals("periodTicks")) {
            JsonElement ticks = data.get("period_ticks");
            return ticks == null ? OptionalInt.empty() : OptionalInt.of(ticks.getAsInt());
        }
        return UNKNOWN;
    }

    /** Reads a text field. */
    static @Nullable Component text(JsonObject data, String field) {
        JsonElement value = data.get(field);
        return value == null ? null : Text.fromJson(value.toString());
    }

    /** Reads a sound that is named or made in place. */
    static Sound sound(JsonElement value) {
        if (value.isJsonObject()) {
            JsonObject made = value.getAsJsonObject();
            JsonElement range = made.get("range");
            return new InlineSound(NamespacedKey.fromString(made.get("sound_id").getAsString()),
                    range == null ? null : range.getAsFloat());
        }
        NamespacedKey key = NamespacedKey.fromString(value.getAsString());
        Sound known = key == null ? null : RegistryAccess.registryAccess().getRegistry(RegistryKey.SOUND_EVENT)
                .get(key);
        return known != null ? known : new InlineSound(key, null);
    }
}
