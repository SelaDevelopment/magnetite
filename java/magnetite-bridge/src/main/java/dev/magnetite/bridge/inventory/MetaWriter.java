package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.nbt.Snbt;
import dev.magnetite.bridge.server.Text;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import net.kyori.adventure.text.Component;
import org.bukkit.Material;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.inventory.ItemFlag;
import org.jspecify.annotations.Nullable;

/** Writes one item meta as the map of a configuration file. */
final class MetaWriter {

    private static final Object[] NO_ARGS = {};

    private final ItemMetaHandler meta;
    // Components without a field so far.
    private final Map<String, Object> left;
    private final Map<String, Object> out = new LinkedHashMap<>();

    MetaWriter(ItemMetaHandler meta) {
        this.meta = meta;
        this.left = new LinkedHashMap<>(meta.raw());
    }

    /** Returns the map. */
    Map<String, Object> write() {
        out.put(SavedMeta.TYPE, meta.kind().name());
        names();
        settings();
        components();
        if (left.remove("custom_data") instanceof Map<?, ?> data) {
            out.put("custom", SavedMeta.pack(MetaComponents.castMap(data)));
        }
        List<String> removed = left.keySet().stream().filter(name -> name.startsWith("!"))
                .map(name -> SavedMeta.full(name.substring(1))).toList();
        left.keySet().removeIf(name -> name.startsWith("!"));
        // Holds the place of the packed components.
        out.put(SavedMeta.UNHANDLED, "");
        if (!meta.persistentData().isEmpty()) {
            out.put(SavedMeta.PLUGIN_DATA, Snbt.pretty(meta.persistentData().toNbt()));
        }
        own();
        if (!removed.isEmpty()) {
            out.put(SavedMeta.REMOVED, new ArrayList<>(removed));
        }
        if (left.isEmpty()) {
            out.remove(SavedMeta.UNHANDLED);
        } else {
            Map<String, Object> rest = Nbt.compound();
            left.forEach((name, value) -> rest.put(SavedMeta.full(name), value));
            out.put(SavedMeta.UNHANDLED, SavedMeta.pack(rest));
        }
        return out;
    }

    private @Nullable Object ask(String name) {
        Object value = MetaComponents.handle(meta, meta.raw(), meta.kind(), name, NO_ARGS);
        return value == MetaComponents.UNHANDLED ? MetaProperties.handle(meta.raw(), name, NO_ARGS) : value;
    }

    // Writes a component as the value a method returns.
    private void call(String component, String field, String method) {
        Object value = left.containsKey(component) ? ask(method) : null;
        if (value != null) {
            left.remove(component);
            out.put(field, value);
        }
    }

    // Writes a component that is saved as a name.
    private void name(String component, String field, boolean upper) {
        if (left.get(component) instanceof String value) {
            left.remove(component);
            out.put(field, upper ? value.toUpperCase(Locale.ROOT) : value);
        }
    }

    private void number(String component, String field) {
        if (left.get(component) instanceof Number value) {
            left.remove(component);
            out.put(field, value.intValue());
        }
    }

    private static Map<String, Object> levels(Map<Enchantment, Integer> enchantments) {
        Map<String, Object> levels = new LinkedHashMap<>();
        enchantments.forEach((enchantment, level) -> levels.put(enchantment.getKey().toString(), level));
        return levels;
    }

    private static List<Object> texts(List<?> lines) {
        List<Object> out = new ArrayList<>();
        lines.forEach(line -> out.add(MetaText.json((Component) line)));
        return out;
    }

    // Both names with the lore.
    private void names() {
        Component name = meta.customName();
        if (name != null) {
            out.put("display-name", MetaText.json(name));
        }
        Component itemName = meta.itemName();
        if (itemName != null) {
            out.put("item-name", MetaText.json(itemName));
        }
        if (!meta.lore().isEmpty()) {
            out.put("lore", texts(meta.lore()));
        }
    }

    private void settings() {
        call("custom_model_data", "custom-model-data", "getCustomModelDataComponent");
        number("enchantable", "enchantable");
        if (ComponentAdapters.map(left.get("enchantable")).get("value") instanceof Number value) {
            left.remove("enchantable");
            out.put("enchantable", value.intValue());
        }
        if (left.remove("block_state") instanceof Map<?, ?> state) {
            out.put("BlockStateTag", new TreeMap<>(MetaComponents.castMap(state)));
        }
        if (!meta.enchants().isEmpty()) {
            out.put("enchants", levels(meta.enchants()));
        }
        if (meta.attributes().set()) {
            Map<String, Object> modifiers = new LinkedHashMap<>();
            meta.attributes().all().asMap().forEach((attribute, held) ->
                    modifiers.put(attribute.getKey().toString(), new ArrayList<>(held)));
            out.put("attribute-modifiers", modifiers);
        }
        if (meta.repairCost() > 0) {
            out.put("repair-cost", meta.repairCost());
        }
        tooltip();
        name("tooltip_style", "tool-tip-style", false);
        name("item_model", "item-model", false);
        if (meta.unbreakable()) {
            out.put("Unbreakable", true);
        }
    }

    // Hidden lines that no flag names stay packed.
    private void tooltip() {
        Collection<ItemFlag> flags = MetaProperties.flags(meta.raw());
        if (!flags.isEmpty()) {
            out.put("ItemFlags", new ArrayList<>(flags.stream().map(ItemFlag::name).toList()));
        }
        if (ComponentAdapters.b(ComponentAdapters.map(left.get("tooltip_display")).get("hide_tooltip"), false)) {
            out.put("hide-tool-tip", true);
        }
        Map<String, Object> named = new LinkedHashMap<>();
        MetaProperties.setFlags(named, flags.toArray(ItemFlag[]::new), true);
        if (MetaProperties.hiddenNames(named).containsAll(MetaProperties.hiddenNames(meta.raw()))) {
            left.remove("tooltip_display");
        }
    }

    private void components() {
        call("enchantment_glint_override", "enchantment-glint-override", "getEnchantmentGlintOverride");
        if (left.remove("glider") != null) {
            out.put("glider", true);
        }
        if (ComponentAdapters.map(left.get("damage_resistant")).get("types") instanceof String types) {
            left.remove("damage_resistant");
            out.put("damage-resistant", types);
        }
        number("max_stack_size", "max-stack-size");
        name("rarity", "rarity", true);
        call("use_remainder", "use-remainder", "getUseRemainder");
        call("use_cooldown", "use-cooldown", "getUseCooldown");
        call("food", "food", "getFood");
        call("tool", "tool", "getTool");
        call("equippable", "equippable", "getEquippable");
        call("jukebox_playable", "jukebox-playable", "getJukeboxPlayable");
        Integer damage = meta.damage();
        if (damage != null) {
            out.put("Damage", damage);
        }
        number("max_damage", "max-damage");
    }

    // What only this kind of meta shows.
    private void own() {
        switch (meta.kind()) {
            case ARMOR, COLORABLE_ARMOR, LEATHER_ARMOR -> armor();
            case ENCHANTED -> {
                Object stored = left.remove("stored_enchantments");
                if (stored != null) {
                    out.put("stored-enchants", levels(MetaKinds.enchantments(stored)));
                }
            }
            case TILE_ENTITY -> tile();
            case SPAWN_EGG, ENTITY_TAG -> {
                Object data = left.remove("entity_data");
                if (data != null) {
                    Map<String, Object> packed = Nbt.compound();
                    packed.put(SavedMeta.ENTITY_DATA, data);
                    out.put(SavedMeta.INTERNAL, SavedMeta.pack(packed));
                }
            }
            case ARMOR_STAND -> {
                if (left.remove("entity_data") instanceof Map<?, ?> data) {
                    out.put(SavedMeta.ENTITY_DATA, SavedMeta.pack(MetaComponents.castMap(data)));
                }
            }
            case SUSPICIOUS_STEW -> call("suspicious_stew_effects", "effects", "getCustomEffects");
            case MUSIC_INSTRUMENT -> name("instrument", "instrument", false);
            case OMINOUS_BOTTLE -> number("ominous_bottle_amplifier", "ominous-bottle-amplifier");
            case TROPICAL_FISH_BUCKET -> {
                name("tropical_fish/pattern", "fish-pattern", true);
                name("tropical_fish/base_color", "fish-base-color", true);
                name("tropical_fish/pattern_color", "fish-pattern-color", true);
            }
            case AXOLOTL_BUCKET -> name("axolotl/variant", "axolotl-variant", true);
            case KNOWLEDGE_BOOK -> {
                if (left.remove("recipes") instanceof List<?> recipes) {
                    out.put("Recipes", new ArrayList<>(recipes));
                }
            }
            case SHIELD -> {
                name("base_color", "base-color", true);
                call("banner_patterns", "patterns", "getPatterns");
            }
            case BANNER -> call("banner_patterns", "patterns", "getPatterns");
            case FIREWORK -> firework();
            case FIREWORK_EFFECT -> call("firework_explosion", "firework-effect", "getEffect");
            case MAP -> {
                number("map_id", "map-id");
                if (meta.scaling()) {
                    out.put("scaling", true);
                }
            }
            case BUNDLE -> call("bundle_contents", "items", "getItems");
            case CROSSBOW -> call("charged_projectiles", "charged-projectiles", "getChargedProjectiles");
            case SKULL -> {
                call("profile", "skull-owner", "getPlayerProfile");
                name("note_block_sound", "note_block_sound", false);
            }
            case BOOK -> call("writable_book_content", "pages", "getPages");
            case BOOK_SIGNED -> book();
            case COMPASS -> compass();
            case POTION -> potion();
            case UNSPECIFIC -> {
            }
        }
    }

    private void armor() {
        List<String> shown = meta.kind().components();
        if (shown.contains("trim") && left.get("trim") instanceof Map<?, ?> trim
                && trim.get("material") instanceof String && trim.get("pattern") instanceof String) {
            left.remove("trim");
            out.put("trim", new LinkedHashMap<>(trim));
        }
        if (shown.contains("dyed_color")) {
            call("dyed_color", "color", "getColor");
        }
    }

    private void tile() {
        Map<String, Object> packed = Nbt.compound();
        Map<String, Object> components = Nbt.compound();
        for (String name : meta.kind().components()) {
            Object value = left.remove(name);
            if (value != null && name.equals("block_entity_data")) {
                packed.put(SavedMeta.TILE_DATA, value);
            } else if (value != null) {
                components.put(SavedMeta.full(name), value);
            }
        }
        if (!components.isEmpty()) {
            packed.put(SavedMeta.TILE_COMPONENTS, components);
        }
        if (!packed.isEmpty()) {
            out.put(SavedMeta.INTERNAL, SavedMeta.pack(packed));
        }
        Material block = meta.block();
        if (block != null) {
            out.put(SavedMeta.TILE_BLOCK, block.name());
        }
    }

    private void firework() {
        if (left.remove("fireworks") == null) {
            return;
        }
        if (ask("getEffects") instanceof List<?> effects && !effects.isEmpty()) {
            out.put("firework-effects", new ArrayList<>(effects));
        }
        if (Boolean.TRUE.equals(ask("hasPower"))) {
            out.put("power", ask("getPower"));
        }
    }

    private void book() {
        if (left.remove("written_book_content") instanceof Map<?, ?> content) {
            MetaComponents.put(out, "title", ask("getTitle"));
            MetaComponents.put(out, "author", ask("getAuthor"));
            if (ask("pages") instanceof List<?> pages && !pages.isEmpty()) {
                out.put("pages", texts(pages));
            }
            if (ComponentAdapters.b(content.get("resolved"), false)) {
                out.put("resolved", true);
            }
            MetaComponents.put(out, "generation", content.get("generation"));
        }
    }

    private void compass() {
        if (left.remove("lodestone_tracker") instanceof Map<?, ?> tracker) {
            if (tracker.get("target") instanceof Map<?, ?> target && target.get("pos") instanceof int[] pos
                    && pos.length == 3) {
                out.put("LodestonePosWorld", target.get("dimension"));
                out.put("LodestonePosX", pos[0]);
                out.put("LodestonePosY", pos[1]);
                out.put("LodestonePosZ", pos[2]);
            }
            out.put("LodestoneTracked", ComponentAdapters.b(tracker.get("tracked"), true));
        }
    }

    private void potion() {
        if (left.remove("potion_contents") instanceof Map<?, ?> contents) {
            MetaComponents.put(out, "potion-type", contents.get("potion"));
            MetaComponents.put(out, "custom-color", ask("getColor"));
            MetaComponents.put(out, "custom-name", contents.get("custom_name"));
            if (ask("getCustomEffects") instanceof List<?> effects && !effects.isEmpty()) {
                out.put("custom-effects", new ArrayList<>(effects));
            }
        }
    }
}
