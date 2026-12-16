package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.Namespaced;
import com.google.common.base.Preconditions;
import dev.magnetite.bridge.nbt.Nbt;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.set.RegistryKeySet;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.Tag;
import org.bukkit.damage.DamageType;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.tag.DamageTypeTags;
import org.jspecify.annotations.Nullable;

/** Item meta settings every item has. */
@SuppressWarnings({"deprecation", "removal"})
final class MetaProperties {

    private static final String FIRE = "#minecraft:is_fire";
    private static final int MAX_STACK = 99;

    private static final Map<String, String> COMPONENTS = Map.ofEntries(
            Map.entry("hasCustomModelDataComponent", "custom_model_data"),
            Map.entry("hasEnchantable", "enchantable"),
            Map.entry("hasTooltipStyle", "tooltip_style"),
            Map.entry("hasItemModel", "item_model"),
            Map.entry("hasEnchantmentGlintOverride", "enchantment_glint_override"),
            Map.entry("isGlider", "glider"),
            Map.entry("hasDamageResistant", "damage_resistant"),
            Map.entry("hasMaxStackSize", "max_stack_size"),
            Map.entry("hasMaxDamage", "max_damage"),
            Map.entry("hasRarity", "rarity"),
            Map.entry("hasUseRemainder", "use_remainder"),
            Map.entry("hasUseCooldown", "use_cooldown"),
            Map.entry("hasFood", "food"),
            Map.entry("hasTool", "tool"),
            Map.entry("hasEquippable", "equippable"),
            Map.entry("hasJukeboxPlayable", "jukebox_playable"),
            Map.entry("hasDestroyableKeys", "can_break"),
            Map.entry("hasPlaceableKeys", "can_place_on"));

    private static final Set<String> ADDITIONAL = Set.of("minecraft:banner_patterns", "minecraft:bees",
            "minecraft:block_entity_data", "minecraft:block_state", "minecraft:bundle_contents",
            "minecraft:charged_projectiles", "minecraft:container", "minecraft:container_loot",
            "minecraft:firework_explosion", "minecraft:fireworks", "minecraft:instrument",
            "minecraft:jukebox_playable", "minecraft:map_id",
            "minecraft:painting/variant", "minecraft:pot_decorations", "minecraft:potion_contents",
            "minecraft:tropical_fish/pattern", "minecraft:written_book_content");

    private MetaProperties() {
    }

    /** Handles one call. */
    static @Nullable Object handle(Map<String, Object> raw, String name, Object[] args) {
        if (args.length == 1) {
            return write(raw, name, args[0]);
        }
        if (args.length > 1) {
            return MetaComponents.UNHANDLED;
        }
        String component = COMPONENTS.get(name);
        return component != null ? (Object) raw.containsKey(component) : read(raw, name);
    }

    private static @Nullable Object read(Map<String, Object> raw, String name) {
        return switch (name) {
            case "hasCustomModelData" -> !modelData(raw).getFloats().isEmpty();
            case "getCustomModelData" -> {
                List<Float> floats = modelData(raw).getFloats();
                Preconditions.checkState(!floats.isEmpty(),
                        "We don't have CustomModelData! Check hasCustomModelData first!");
                yield floats.getFirst().intValue();
            }
            case "getCustomModelDataComponent" -> modelData(raw);
            case "getEnchantable" -> ComponentAdapters.i(
                    ComponentAdapters.map(required(raw, "enchantable", "Enchantable")).get("value"), 1);
            case "isHideTooltip" -> ComponentAdapters.b(display(raw).get("hide_tooltip"), false);
            case "getTooltipStyle" -> MetaComponents.key(raw.get("tooltip_style"));
            case "getItemModel" -> MetaComponents.key(raw.get("item_model"));
            case "getEnchantmentGlintOverride" -> ComponentAdapters.b(
                    required(raw, "enchantment_glint_override", "enchantment_glint_override"), false);
            case "isFireResistant" -> FIRE.equals(resistantTypes(raw));
            case "getDamageResistant" -> {
                NamespacedKey tag = resistantTypes(raw) instanceof String types && types.startsWith("#")
                        ? NamespacedKey.fromString(types.substring(1)) : null;
                yield tag == null ? null : Bukkit.getTag(DamageTypeTags.REGISTRY_DAMAGE_TYPES, tag, DamageType.class);
            }
            case "getDamageResistantTypes" -> ComponentAdapters.keySet(RegistryKey.DAMAGE_TYPE, resistantTypes(raw));
            case "getMaxStackSize" -> ComponentAdapters.i(required(raw, "max_stack_size", "max_stack_size"), 1);
            case "getMaxDamage" -> ComponentAdapters.i(required(raw, "max_damage", "max_damage"), 1);
            case "getRarity" -> {
                ItemRarity rarity = ComponentAdapters.byName(ItemRarity.class, required(raw, "rarity", "rarity"));
                yield rarity == null ? ItemRarity.COMMON : rarity;
            }
            case "getUseRemainder" -> raw.containsKey("use_remainder")
                    ? ComponentAdapters.stack(raw.get("use_remainder")) : null;
            case "getUseCooldown" -> new MetaViews.UseCooldownView(raw.get("use_cooldown"));
            case "getFood" -> new MetaViews.FoodView(raw.get("food"));
            case "getTool" -> new MetaViews.ToolView(raw.get("tool"));
            case "getEquippable" -> new MetaViews.EquippableView(raw.get("equippable"));
            case "getJukeboxPlayable" -> new MetaViews.JukeboxView(raw.get("jukebox_playable"));
            case "getCanDestroy" -> materials(raw.get("can_break"));
            case "getCanPlaceOn" -> materials(raw.get("can_place_on"));
            case "getDestroyableKeys" -> keys(raw.get("can_break"));
            case "getPlaceableKeys" -> keys(raw.get("can_place_on"));
            default -> MetaComponents.UNHANDLED;
        };
    }

    // Writes one setting.
    private static @Nullable Object write(Map<String, Object> raw, String name, @Nullable Object value) {
        switch (name) {
            case "setCustomModelData" -> {
                MetaViews.CustomModelDataView view = new MetaViews.CustomModelDataView(null);
                if (value instanceof Integer model) {
                    view.setFloats(List.of(model.floatValue()));
                }
                putView(raw, "custom_model_data", value == null ? null : view);
            }
            case "setCustomModelDataComponent" -> putView(raw, "custom_model_data", value);
            case "setEnchantable" -> {
                Preconditions.checkArgument(!(value instanceof Integer v) || v > 0,
                        "argument enchantable must be positive: %s", value);
                MetaComponents.put(raw, "enchantable", value == null ? null : single("value", value));
            }
            case "setHideTooltip" -> {
                Map<String, Object> display = display(raw);
                MetaComponents.put(display, "hide_tooltip",
                        Boolean.TRUE.equals(value) ? ComponentAdapters.flag(true) : null);
                saveDisplay(raw, display);
            }
            case "setTooltipStyle" -> MetaComponents.put(raw, "tooltip_style", value == null ? null : value.toString());
            case "setItemModel" -> MetaComponents.put(raw, "item_model", value == null ? null : value.toString());
            case "setEnchantmentGlintOverride" -> MetaComponents.put(raw, "enchantment_glint_override",
                    value == null ? null : ComponentAdapters.flag((Boolean) value));
            case "setGlider" -> MetaComponents.put(raw, "glider", Boolean.TRUE.equals(value) ? Nbt.compound() : null);
            case "setFireResistant" -> MetaComponents.put(raw, "damage_resistant",
                    Boolean.TRUE.equals(value) ? single("types", FIRE) : null);
            case "setDamageResistant" -> MetaComponents.put(raw, "damage_resistant",
                    value == null ? null : single("types", "#" + ((Tag<?>) value).getKey()));
            case "setDamageResistantTypes" -> MetaComponents.put(raw, "damage_resistant",
                    value == null ? null : single("types", ComponentAdapters.keySetNbt((RegistryKeySet<?>) value)));
            case "setMaxStackSize" -> {
                Preconditions.checkArgument(!(value instanceof Integer v) || v > 0 && v <= MAX_STACK,
                        "argument max must be in [1, %s]: %s", MAX_STACK, value);
                MetaComponents.put(raw, "max_stack_size", value);
            }
            case "setMaxDamage" -> {
                Preconditions.checkArgument(!(value instanceof Integer v) || v > 0,
                        "argument maxDamage must be positive: %s", value);
                MetaComponents.put(raw, "max_damage", value);
            }
            case "setRarity" -> MetaComponents.put(raw, "rarity",
                    value == null ? null : ComponentAdapters.lower((ItemRarity) value));
            case "setUseRemainder" -> MetaComponents.put(raw, "use_remainder",
                    value instanceof ItemStack stack && !stack.isEmpty() ? ComponentAdapters.stackNbt(stack) : null);
            case "setUseCooldown" -> putView(raw, "use_cooldown", value);
            case "setFood" -> putView(raw, "food", value);
            case "setTool" -> putView(raw, "tool", value);
            case "setEquippable" -> putView(raw, "equippable", value);
            case "setJukeboxPlayable" -> putView(raw, "jukebox_playable", value);
            case "setCanDestroy", "setDestroyableKeys" -> putBlocks(raw, "can_break", value);
            case "setCanPlaceOn", "setPlaceableKeys" -> putBlocks(raw, "can_place_on", value);
            default -> {
                return MetaComponents.UNHANDLED;
            }
        }
        return null;
    }

    // Returns a component the API only reads when it is set.
    private static Object required(Map<String, Object> raw, String component, String label) {
        Object value = raw.get(component);
        Preconditions.checkState(value != null, "We don't have %s! Check %s first!", label, checks(component));
        return value;
    }

    // The method that tells whether a component is set.
    private static String checks(String component) {
        StringBuilder out = new StringBuilder("has");
        for (String word : component.split("_")) {
            out.append(Character.toUpperCase(word.charAt(0))).append(word, 1, word.length());
        }
        return out.toString();
    }

    private static MetaViews.CustomModelDataView modelData(Map<String, Object> raw) {
        return new MetaViews.CustomModelDataView(raw.get("custom_model_data"));
    }

    private static @Nullable Object resistantTypes(Map<String, Object> raw) {
        return ComponentAdapters.map(raw.get("damage_resistant")).get("types");
    }

    private static void putView(Map<String, Object> raw, String component, @Nullable Object view) {
        MetaComponents.put(raw, component, view == null ? null : MetaViews.saved(view));
    }

    private static Map<String, Object> single(String field, Object value) {
        Map<String, Object> out = Nbt.compound();
        out.put(field, value);
        return out;
    }

    // Blocks an item may break or be placed on in adventure mode.

    private static Set<Namespaced> keys(@Nullable Object saved) {
        Set<Namespaced> out = new LinkedHashSet<>();
        for (Object predicate : saved instanceof Map<?, ?> ? List.of(saved) : ComponentAdapters.list(saved)) {
            RegistryKeySet<?> blocks = ComponentAdapters.keySet(RegistryKey.BLOCK,
                    ComponentAdapters.map(predicate).get("blocks"));
            if (blocks != null) {
                blocks.values().forEach(k -> out.add(new NamespacedKey(k.key().namespace(), k.key().value())));
            }
        }
        return out;
    }

    private static Set<Material> materials(@Nullable Object saved) {
        Set<Material> out = new LinkedHashSet<>();
        for (Namespaced key : keys(saved)) {
            Material block = Registry.MATERIAL.get((NamespacedKey) key);
            if (block != null) {
                out.add(block);
            }
        }
        return out;
    }

    private static void putBlocks(Map<String, Object> raw, String component, @Nullable Object value) {
        List<Object> predicates = new ArrayList<>();
        if (value instanceof Collection<?> blocks) {
            for (Object block : blocks) {
                String name = block instanceof Material material ? material.getKey().toString() : String.valueOf(block);
                predicates.add(single("blocks", name));
            }
        }
        MetaComponents.put(raw, component,
                predicates.isEmpty() ? null : predicates.size() == 1 ? predicates.getFirst() : predicates);
    }

    // Item flags.

    private static Set<String> hidden(ItemFlag flag) {
        return switch (flag) {
            case HIDE_ENCHANTS -> Set.of("minecraft:enchantments");
            case HIDE_ATTRIBUTES -> Set.of("minecraft:attribute_modifiers");
            case HIDE_UNBREAKABLE -> Set.of("minecraft:unbreakable");
            case HIDE_DESTROYS -> Set.of("minecraft:can_break");
            case HIDE_PLACED_ON -> Set.of("minecraft:can_place_on");
            case HIDE_ADDITIONAL_TOOLTIP -> ADDITIONAL;
            case HIDE_DYE -> Set.of("minecraft:dyed_color");
            case HIDE_ARMOR_TRIM -> Set.of("minecraft:trim");
            case HIDE_STORED_ENCHANTS -> Set.of("minecraft:stored_enchantments");
        };
    }

    private static Map<String, Object> display(Map<String, Object> raw) {
        return ComponentAdapters.map(raw.get("tooltip_display"));
    }

    private static void saveDisplay(Map<String, Object> raw, Map<String, Object> display) {
        MetaComponents.put(raw, "tooltip_display", display.isEmpty() ? null : display);
    }

    /** Returns the components whose lines are hidden. */
    static Set<String> hiddenNames(Map<String, Object> raw) {
        Set<String> names = new LinkedHashSet<>();
        ComponentAdapters.list(display(raw).get("hidden_components")).forEach(name -> names.add(String.valueOf(name)));
        return names;
    }

    /** Lists the item flags whose components are all hidden. */
    static Set<ItemFlag> flags(Map<String, Object> raw) {
        Set<String> names = hiddenNames(raw);
        Set<ItemFlag> out = EnumSet.noneOf(ItemFlag.class);
        for (ItemFlag flag : ItemFlag.values()) {
            if (names.containsAll(hidden(flag))) {
                out.add(flag);
            }
        }
        return out;
    }

    /** Hides or shows the components of some item flags. */
    static void setFlags(Map<String, Object> raw, ItemFlag[] flags, boolean hide) {
        Set<String> names = hiddenNames(raw);
        for (ItemFlag flag : flags) {
            if (hide) {
                names.addAll(hidden(flag));
            } else {
                names.removeAll(hidden(flag));
            }
        }
        Map<String, Object> display = display(raw);
        MetaComponents.put(display, "hidden_components", names.isEmpty() ? null : new ArrayList<Object>(names));
        saveDisplay(raw, display);
    }
}
