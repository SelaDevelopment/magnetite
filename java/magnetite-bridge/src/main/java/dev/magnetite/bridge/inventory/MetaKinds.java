package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.entity.MagnetiteEntitySnapshot;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.datacomponent.item.ItemArmorTrim;
import io.papermc.paper.potion.SuspiciousEffectEntry;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.TreeMap;
import org.bukkit.DyeColor;
import org.bukkit.MusicInstrument;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.Axolotl;
import org.bukkit.entity.EntitySnapshot;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.TropicalFish;
import org.bukkit.inventory.meta.trim.ArmorTrim;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;
import org.jspecify.annotations.Nullable;

/** Item metas that show one or two components. */
@SuppressWarnings({"deprecation", "removal"})
final class MetaKinds {

    private static final int MAX_AMPLIFIER = 4;
    private static final int DEFAULT_STEW_TICKS = 160;

    private MetaKinds() {
    }

    /** Handles one call of a typed meta. */
    static @Nullable Object handle(Map<String, Object> raw, MetaKind kind, String name, Object[] args) {
        return switch (kind) {
            case ARMOR -> trim(raw, name, args);
            case ENCHANTED -> stored(raw, name, args);
            case SPAWN_EGG -> egg(raw, name, args);
            case SUSPICIOUS_STEW -> stew(raw, name, args);
            case MUSIC_INSTRUMENT -> horn(raw, name, args);
            case OMINOUS_BOTTLE -> ominous(raw, name, args);
            case TROPICAL_FISH_BUCKET -> fish(raw, name, args);
            case AXOLOTL_BUCKET -> axolotl(raw, name, args);
            case KNOWLEDGE_BOOK -> recipes(raw, name, args);
            case ARMOR_STAND -> stand(raw, name, args);
            default -> MetaComponents.UNHANDLED;
        };
    }

    // Reads a component through its Paper value.
    private static <T> @Nullable T get(Map<String, Object> raw, String component, Class<T> type) {
        Object nbt = raw.get(component);
        return nbt == null ? null : type.cast(adapter(component).read(nbt));
    }

    // Writes a component or removes it.
    private static void set(Map<String, Object> raw, String component, @Nullable Object value) {
        if (value == null) {
            raw.remove(component);
        } else {
            raw.put(component, adapter(component).write(value));
        }
    }

    @SuppressWarnings("unchecked")
    private static ComponentAdapters.Adapter<Object> adapter(String component) {
        return (ComponentAdapters.Adapter<Object>) Objects.requireNonNull(
                ComponentAdapters.valued("minecraft:" + component), component);
    }

    private static <T> T present(@Nullable T value, String text) {
        Preconditions.checkState(value != null, text);
        return value;
    }

    // Armor trims.

    /** Handles the trim of an armor. */
    static @Nullable Object trim(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "hasTrim" -> {
                return raw.containsKey("trim");
            }
            case "getTrim" -> {
                ItemArmorTrim trim = get(raw, "trim", ItemArmorTrim.class);
                return trim == null ? null : trim.armorTrim();
            }
            case "setTrim" -> {
                set(raw, "trim", args[0] == null ? null : ItemArmorTrim.itemArmorTrim((ArmorTrim) args[0]).build());
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Enchanted books.

    /** Makes a map of enchantments in the order of their keys. */
    static Map<Enchantment, Integer> sorted() {
        return new TreeMap<>((a, b) -> a.getKey().toString().compareTo(b.getKey().toString()));
    }

    /** Reads enchantments and their levels. */
    static Map<Enchantment, Integer> enchantments(@Nullable Object nbt) {
        Map<Enchantment, Integer> out = sorted();
        ComponentAdapters.map(nbt).forEach((key, level) -> {
            NamespacedKey id = NamespacedKey.fromString(key);
            Enchantment enchantment = id == null ? null : Registry.ENCHANTMENT.get(id);
            if (enchantment != null) {
                out.put(enchantment, ComponentAdapters.i(level, 1));
            }
        });
        return out;
    }

    /** Writes enchantments and their levels. */
    static Map<String, Object> enchantmentNbt(Map<Enchantment, Integer> enchantments) {
        Map<String, Object> out = Nbt.compound();
        enchantments.forEach((enchantment, level) -> out.put(enchantment.getKey().toString(), level));
        return out;
    }

    /** Adds an enchantment and tells whether something changed. */
    static boolean add(Map<Enchantment, Integer> to, Object[] args) {
        Enchantment enchantment = (Enchantment) args[0];
        int level = (Integer) args[1];
        if (!(Boolean) args[2] && (level < enchantment.getStartLevel() || level > enchantment.getMaxLevel())) {
            return false;
        }
        Integer previous = to.put(enchantment, level);
        return previous == null || previous != level;
    }

    /** Tells whether an enchantment conflicts with one of a map. */
    static boolean conflicts(Map<Enchantment, Integer> with, Enchantment enchantment) {
        return with.keySet().stream().anyMatch(enchantment::conflictsWith);
    }

    private static @Nullable Object stored(Map<String, Object> raw, String name, Object[] args) {
        Map<Enchantment, Integer> held = enchantments(raw.get("stored_enchantments"));
        switch (name) {
            case "hasStoredEnchants" -> {
                return !held.isEmpty();
            }
            case "hasStoredEnchant" -> {
                return held.containsKey((Enchantment) args[0]);
            }
            case "getStoredEnchantLevel" -> {
                return held.getOrDefault((Enchantment) args[0], 0);
            }
            case "getStoredEnchants" -> {
                return Collections.unmodifiableMap(held);
            }
            case "hasConflictingStoredEnchant" -> {
                return conflicts(held, (Enchantment) args[0]);
            }
            case "addStoredEnchant" -> {
                boolean changed = add(held, args);
                if (changed) {
                    raw.put("stored_enchantments", enchantmentNbt(held));
                }
                return changed;
            }
            case "removeStoredEnchant" -> {
                boolean changed = held.remove((Enchantment) args[0]) != null;
                if (held.isEmpty()) {
                    raw.remove("stored_enchantments");
                } else if (changed) {
                    raw.put("stored_enchantments", enchantmentNbt(held));
                }
                return changed;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Spawn eggs.

    private static @Nullable Object egg(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "getSpawnedType" -> throw new UnsupportedOperationException(
                    "Must check item type to get spawned type");
            case "setSpawnedType" -> throw new UnsupportedOperationException(
                    "Must change item type to set spawned type");
            case "getCustomSpawnedType" -> {
                EntitySnapshot held = MagnetiteEntitySnapshot.fromTag(ComponentAdapters.map(raw.get("entity_data")));
                return held == null ? null : held.getEntityType();
            }
            case "getSpawnedEntity" -> {
                return MagnetiteEntitySnapshot.fromTag(ComponentAdapters.map(raw.get("entity_data")));
            }
            case "setCustomSpawnedType" -> {
                EntityType type = (EntityType) args[0];
                if (type == null) {
                    raw.remove("entity_data");
                } else {
                    Map<String, Object> data = Nbt.compound();
                    data.put("id", type.getKey().toString());
                    raw.put("entity_data", data);
                }
                return null;
            }
            case "setSpawnedEntity" -> {
                raw.put("entity_data", ((MagnetiteEntitySnapshot) args[0]).toTag());
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Suspicious stews.

    private static List<PotionEffect> stewEffects(Map<String, Object> raw) {
        List<PotionEffect> out = new ArrayList<>();
        for (Object o : ComponentAdapters.list(raw.get("suspicious_stew_effects"))) {
            Map<String, Object> entry = ComponentAdapters.map(o);
            NamespacedKey id = MetaComponents.key(entry.get("id"));
            PotionEffectType type = id == null ? null : Registry.EFFECT.get(id);
            if (type != null) {
                out.add(new PotionEffect(type, ComponentAdapters.i(entry.get("duration"), DEFAULT_STEW_TICKS), 0));
            }
        }
        return out;
    }

    private static void writeStew(Map<String, Object> raw, List<PotionEffect> effects) {
        List<Object> out = new ArrayList<>();
        for (PotionEffect effect : effects) {
            Map<String, Object> entry = Nbt.compound();
            entry.put("id", effect.getType().getKey().toString());
            if (effect.getDuration() != DEFAULT_STEW_TICKS) {
                entry.put("duration", effect.getDuration());
            }
            out.add(entry);
        }
        if (out.isEmpty()) {
            raw.remove("suspicious_stew_effects");
        } else {
            raw.put("suspicious_stew_effects", out);
        }
    }

    private static @Nullable Object stew(Map<String, Object> raw, String name, Object[] args) {
        List<PotionEffect> held = stewEffects(raw);
        switch (name) {
            case "hasCustomEffects" -> {
                return !held.isEmpty();
            }
            case "getCustomEffects" -> {
                return List.copyOf(held);
            }
            case "hasCustomEffect" -> {
                return indexOf(held, (PotionEffectType) args[0]) >= 0;
            }
            case "addCustomEffect" -> {
                PotionEffectType type = args[0] instanceof SuspiciousEffectEntry e ? e.effect()
                        : ((PotionEffect) args[0]).getType();
                int duration = args[0] instanceof SuspiciousEffectEntry e ? e.duration()
                        : ((PotionEffect) args[0]).getDuration();
                int index = indexOf(held, type);
                if (index >= 0 && (!(Boolean) args[1] || held.get(index).getDuration() == duration)) {
                    return false;
                }
                // A stew may hold an effect more than once.
                held.add(new PotionEffect(type, duration, 0));
                writeStew(raw, held);
                return true;
            }
            case "removeCustomEffect" -> {
                boolean changed = held.removeIf(e -> e.getType().equals(args[0]));
                writeStew(raw, held);
                return changed;
            }
            case "clearCustomEffects" -> {
                raw.remove("suspicious_stew_effects");
                return !held.isEmpty();
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    private static int indexOf(List<PotionEffect> effects, PotionEffectType type) {
        for (int i = 0; i < effects.size(); i++) {
            if (effects.get(i).getType().equals(type)) {
                return i;
            }
        }
        return -1;
    }

    // Goat horns.

    private static @Nullable Object horn(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "getInstrument" -> {
                return get(raw, "instrument", MusicInstrument.class);
            }
            case "setInstrument" -> {
                set(raw, "instrument", args[0]);
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Ominous bottles.

    private static @Nullable Object ominous(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "hasAmplifier" -> {
                return raw.containsKey("ominous_bottle_amplifier");
            }
            case "getAmplifier" -> {
                return ComponentAdapters.i(present(raw.get("ominous_bottle_amplifier"),
                        "'ominous_bottle_amplifier' data component is absent. Check hasAmplifier first!"), 0);
            }
            case "setAmplifier" -> {
                int level = (Integer) args[0];
                Preconditions.checkArgument(level >= 0 && level <= MAX_AMPLIFIER,
                        "argument amplifier must be in [0, %s]: %s", MAX_AMPLIFIER, level);
                raw.put("ominous_bottle_amplifier", level);
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Buckets with a fish or an axolotl.

    private static @Nullable Object fish(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "hasPattern" -> {
                return raw.containsKey("tropical_fish/pattern");
            }
            case "hasBodyColor" -> {
                return raw.containsKey("tropical_fish/base_color");
            }
            case "hasPatternColor" -> {
                return raw.containsKey("tropical_fish/pattern_color");
            }
            case "hasVariant" -> {
                return raw.containsKey("tropical_fish/pattern") || raw.containsKey("tropical_fish/base_color")
                        || raw.containsKey("tropical_fish/pattern_color");
            }
            case "getPattern" -> {
                return present(get(raw, "tropical_fish/pattern", TropicalFish.Pattern.class),
                        "Pattern is absent, check hasPattern first!");
            }
            case "getBodyColor" -> {
                return present(get(raw, "tropical_fish/base_color", DyeColor.class),
                        "Body color is absent, check hasBodyColor first!");
            }
            case "getPatternColor" -> {
                return present(get(raw, "tropical_fish/pattern_color", DyeColor.class),
                        "Pattern color is absent, check hasPatternColor first!");
            }
            case "setPattern" -> {
                set(raw, "tropical_fish/pattern", args[0]);
                return null;
            }
            case "setBodyColor" -> {
                set(raw, "tropical_fish/base_color", args[0]);
                return null;
            }
            case "setPatternColor" -> {
                set(raw, "tropical_fish/pattern_color", args[0]);
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    private static @Nullable Object axolotl(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "hasVariant" -> {
                return raw.containsKey("axolotl/variant");
            }
            case "getVariant" -> {
                return present(get(raw, "axolotl/variant", Axolotl.Variant.class),
                        "Variant is absent, check hasVariant first!");
            }
            case "setVariant" -> {
                Preconditions.checkArgument(args[0] != null, "Variant cannot be null!");
                set(raw, "axolotl/variant", args[0]);
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Knowledge books.

    private static List<NamespacedKey> recipeKeys(Map<String, Object> raw) {
        List<NamespacedKey> out = new ArrayList<>();
        for (Object o : ComponentAdapters.list(raw.get("recipes"))) {
            NamespacedKey key = MetaComponents.key(o);
            if (key != null) {
                out.add(key);
            }
        }
        return out;
    }

    private static @Nullable Object recipes(Map<String, Object> raw, String name, Object[] args) {
        List<NamespacedKey> held = recipeKeys(raw);
        switch (name) {
            case "hasRecipes" -> {
                return !held.isEmpty();
            }
            case "getRecipes" -> {
                return Collections.unmodifiableList(held);
            }
            case "setRecipes", "addRecipe" -> {
                if (name.equals("setRecipes")) {
                    held.clear();
                }
                Iterable<?> added = args[0] instanceof Object[] array ? Arrays.asList(array) : (Iterable<?>) args[0];
                for (Object key : added) {
                    if (key != null) {
                        held.add((NamespacedKey) key);
                    }
                }
                List<Object> out = new ArrayList<>();
                held.forEach(key -> out.add(key.toString()));
                if (out.isEmpty()) {
                    raw.remove("recipes");
                } else {
                    raw.put("recipes", out);
                }
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Shields.

    /** Handles the base color of a shield. */
    static @Nullable Object shield(Map<String, Object> raw, String name, Object[] args) {
        switch (name) {
            case "getBaseColor" -> {
                return get(raw, "base_color", DyeColor.class);
            }
            case "setBaseColor" -> {
                set(raw, "base_color", args[0]);
                return null;
            }
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
    }

    // Armor stands.

    private static @Nullable Object stand(Map<String, Object> raw, String name, Object[] args) {
        String field = switch (name) {
            case "isInvisible", "setInvisible" -> "Invisible";
            case "hasNoBasePlate", "setNoBasePlate" -> "NoBasePlate";
            case "shouldShowArms", "setShowArms" -> "ShowArms";
            case "isSmall", "setSmall" -> "Small";
            case "isMarker", "setMarker" -> "Marker";
            default -> "";
        };
        if (field.isEmpty()) {
            return MetaComponents.UNHANDLED;
        }
        Map<String, Object> data = ComponentAdapters.map(raw.get("entity_data"));
        if (args.length == 0) {
            return ComponentAdapters.b(data.get(field), false);
        }
        if ((Boolean) args[0]) {
            data.put("id", "minecraft:armor_stand");
            data.put(field, ComponentAdapters.flag(true));
        } else {
            data.remove(field);
        }
        if (data.keySet().stream().allMatch("id"::equals)) {
            raw.remove("entity_data");
        } else {
            raw.put("entity_data", data);
        }
        return null;
    }
}
