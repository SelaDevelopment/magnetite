package dev.magnetite.bridge.inventory;

import com.destroystokyo.paper.profile.PlayerProfile;
import com.google.common.collect.LinkedHashMultimap;
import com.google.common.collect.Multimap;
import dev.magnetite.bridge.nbt.Nbt;
import dev.magnetite.bridge.persistence.MagnetitePersistentDataContainer;
import dev.magnetite.bridge.registry.OldNames;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.function.Consumer;
import net.kyori.adventure.text.Component;
import org.bukkit.Color;
import org.bukkit.DyeColor;
import org.bukkit.FireworkEffect;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.attribute.Attribute;
import org.bukkit.attribute.AttributeModifier;
import org.bukkit.block.banner.Pattern;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.entity.Axolotl;
import org.bukkit.entity.TropicalFish;
import org.bukkit.inventory.ItemFlag;
import org.bukkit.inventory.ItemRarity;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.BannerMeta;
import org.bukkit.inventory.meta.BookMeta;
import org.bukkit.inventory.meta.Damageable;
import org.bukkit.inventory.meta.FireworkEffectMeta;
import org.bukkit.inventory.meta.FireworkMeta;
import org.bukkit.inventory.meta.ItemMeta;
import org.bukkit.inventory.meta.MapMeta;
import org.bukkit.inventory.meta.PotionMeta;
import org.bukkit.inventory.meta.Repairable;
import org.bukkit.inventory.meta.ShieldMeta;
import org.bukkit.inventory.meta.SkullMeta;
import org.bukkit.inventory.meta.SuspiciousStewMeta;
import org.bukkit.inventory.meta.TropicalFishBucketMeta;
import org.bukkit.inventory.meta.components.CustomModelDataComponent;
import org.bukkit.inventory.meta.components.EquippableComponent;
import org.bukkit.inventory.meta.components.FoodComponent;
import org.bukkit.inventory.meta.components.JukeboxPlayableComponent;
import org.bukkit.inventory.meta.components.ToolComponent;
import org.bukkit.inventory.meta.components.UseCooldownComponent;
import org.bukkit.potion.PotionEffect;
import org.jspecify.annotations.Nullable;

/** Reads one item meta from the map of a configuration file. */
@SuppressWarnings("deprecation")
final class MetaReader {

    private static final BookMeta.Generation[] GENERATIONS = BookMeta.Generation.values();

    private final Map<String, Object> saved;
    private final ItemMeta meta;
    private final ItemMetaHandler handler;

    MetaReader(Map<String, Object> saved, ItemMeta meta, ItemMetaHandler handler) {
        this.saved = saved;
        this.meta = meta;
        this.handler = handler;
    }

    /** Puts every field into the meta. */
    void read(MetaKind kind) {
        settings();
        components();
        own(kind);
        with("custom", String.class, text -> handler.put("custom_data", SavedMeta.unpack(text)));
        with(SavedMeta.UNHANDLED, String.class, this::unhandled);
        list(SavedMeta.REMOVED, String.class).forEach(name ->
                handler.put("!" + SavedMeta.full(SavedMeta.plain(name)), Nbt.compound()));
        Object values = saved.get(SavedMeta.PLUGIN_DATA);
        Object nbt = values instanceof String text ? ItemOps.parseSnbt(text) : OldValues.read(values);
        if (nbt instanceof Map<?, ?> data) {
            handler.persistentData().copyFrom(MagnetitePersistentDataContainer.fromNbt(MetaComponents.castMap(data)));
        }
    }

    // Uses a field when it has the right type.
    private <T> void with(String field, Class<T> type, Consumer<T> use) {
        Object value = saved.get(field);
        if (type.isInstance(value)) {
            use.accept(type.cast(value));
        }
    }

    private void numbered(String field, Consumer<Integer> use) {
        with(field, Number.class, number -> use.accept(number.intValue()));
    }

    private <T> List<T> list(String field, Class<T> type) {
        List<T> out = new ArrayList<>();
        if (saved.get(field) instanceof List<?> list) {
            list.stream().filter(type::isInstance).map(type::cast).forEach(out::add);
        }
        return out;
    }

    private void unhandled(String text) {
        SavedMeta.unpack(text).forEach((name, value) -> handler.put(
                name.startsWith("!") ? "!" + SavedMeta.full(name.substring(1)) : SavedMeta.plain(name), value));
    }

    private void settings() {
        with("display-name", String.class, text -> meta.customName(MetaText.saved(text)));
        with("item-name", String.class, text -> meta.itemName(MetaText.saved(text)));
        List<Component> lore = new ArrayList<>();
        list("lore", Object.class).forEach(line -> lore.add(MetaText.saved(line.toString())));
        meta.lore(lore);
        with("BlockStateTag", Map.class, state -> {
            Map<String, Object> properties = Nbt.compound();
            ((Map<?, ?>) state).forEach((name, value) -> properties.put(name.toString(), value.toString()));
            handler.put("block_state", properties);
        });
        with("enchants", Map.class, levels -> enchantments((Map<?, ?>) levels).forEach(
                (enchantment, level) -> meta.addEnchant(enchantment, level, true)));
        with("attribute-modifiers", Map.class, held -> meta.setAttributeModifiers(modifiers((Map<?, ?>) held)));
        numbered("repair-cost", ((Repairable) meta)::setRepairCost);
        for (String name : list("ItemFlags", String.class)) {
            ItemFlag flag = flag(name);
            if (flag != null) {
                meta.addItemFlags(flag);
            }
        }
        with("hide-tool-tip", Boolean.class, meta::setHideTooltip);
        with("Unbreakable", Boolean.class, meta::setUnbreakable);
        numbered("max-damage", ((Damageable) meta)::setMaxDamage);
        numbered("Damage", ((Damageable) meta)::setDamage);
    }

    private void components() {
        numbered("custom-model-data", meta::setCustomModelData);
        with("custom-model-data", CustomModelDataComponent.class, meta::setCustomModelDataComponent);
        numbered("enchantable", meta::setEnchantable);
        with("tool-tip-style", String.class, key -> handler.put("tooltip_style", key));
        with("item-model", String.class, key -> handler.put("item_model", key));
        with("enchantment-glint-override", Boolean.class, meta::setEnchantmentGlintOverride);
        with("glider", Boolean.class, meta::setGlider);
        with("fire-resistant", Boolean.class, meta::setFireResistant);
        with("damage-resistant", String.class, types -> {
            Map<String, Object> resistant = Nbt.compound();
            resistant.put("types", types);
            handler.put("damage_resistant", resistant);
        });
        numbered("max-stack-size", meta::setMaxStackSize);
        with("rarity", String.class, name -> meta.setRarity(ItemRarity.valueOf(name)));
        with("use-remainder", ItemStack.class, meta::setUseRemainder);
        with("use-cooldown", UseCooldownComponent.class, meta::setUseCooldown);
        with("food", FoodComponent.class, meta::setFood);
        with("tool", ToolComponent.class, meta::setTool);
        with("equippable", EquippableComponent.class, meta::setEquippable);
        with("jukebox-playable", JukeboxPlayableComponent.class, meta::setJukeboxPlayable);
    }

    private static Map<Enchantment, Integer> enchantments(Map<?, ?> levels) {
        Map<Enchantment, Integer> out = MetaKinds.sorted();
        levels.forEach((name, level) -> {
            NamespacedKey key = NamespacedKey.fromString(OldNames.enchantment(name.toString()));
            Enchantment enchantment = key == null ? null : Registry.ENCHANTMENT.get(key);
            if (enchantment != null && level instanceof Number number) {
                out.put(enchantment, number.intValue());
            }
        });
        return out;
    }

    private static Multimap<Attribute, AttributeModifier> modifiers(Map<?, ?> held) {
        Multimap<Attribute, AttributeModifier> out = LinkedHashMultimap.create();
        held.forEach((name, list) -> {
            NamespacedKey key = NamespacedKey.fromString(OldNames.attribute(name.toString()));
            Attribute attribute = key == null ? null : Registry.ATTRIBUTE.get(key);
            if (attribute != null && list instanceof List<?> modifiers) {
                for (Object modifier : modifiers) {
                    if (modifier instanceof AttributeModifier valid) {
                        out.put(attribute, valid);
                    }
                }
            }
        });
        return out;
    }

    private static @Nullable ItemFlag flag(String name) {
        if (name.equals("HIDE_POTION_EFFECTS")) {
            return ItemFlag.HIDE_ADDITIONAL_TOOLTIP;
        }
        for (ItemFlag flag : ItemFlag.values()) {
            if (flag.name().equals(name)) {
                return flag;
            }
        }
        return null;
    }

    // What only this kind of meta shows.
    private void own(MetaKind kind) {
        switch (kind) {
            case ARMOR, COLORABLE_ARMOR, LEATHER_ARMOR -> armor(kind.components());
            case ENCHANTED -> with("stored-enchants", Map.class, levels -> handler.put("stored_enchantments",
                    MetaKinds.enchantmentNbt(enchantments((Map<?, ?>) levels))));
            case TILE_ENTITY -> with(SavedMeta.INTERNAL, String.class, text -> {
                Map<String, Object> packed = SavedMeta.unpack(text);
                ComponentAdapters.map(packed.get(SavedMeta.TILE_COMPONENTS))
                        .forEach((name, value) -> handler.put(SavedMeta.plain(name), value));
                if (packed.get(SavedMeta.TILE_DATA) instanceof Map<?, ?> data) {
                    handler.put("block_entity_data", data);
                }
            });
            case SPAWN_EGG, ENTITY_TAG -> with(SavedMeta.INTERNAL, String.class, text -> {
                if (SavedMeta.unpack(text).get(SavedMeta.ENTITY_DATA) instanceof Map<?, ?> data) {
                    handler.put("entity_data", data);
                }
            });
            case ARMOR_STAND -> with(SavedMeta.ENTITY_DATA, String.class,
                    text -> handler.put("entity_data", SavedMeta.unpack(text)));
            case SUSPICIOUS_STEW -> list("effects", PotionEffect.class)
                    .forEach(effect -> ((SuspiciousStewMeta) meta).addCustomEffect(effect, true));
            case MUSIC_INSTRUMENT -> with("instrument", String.class, key -> handler.put("instrument", key));
            case OMINOUS_BOTTLE -> numbered("ominous-bottle-amplifier",
                    level -> handler.put("ominous_bottle_amplifier", level));
            case TROPICAL_FISH_BUCKET -> fish((TropicalFishBucketMeta) meta);
            case AXOLOTL_BUCKET -> {
                with("axolotl-variant", String.class,
                        name -> handler.put("axolotl/variant", name.toLowerCase(Locale.ROOT)));
                numbered("axolotl-variant", number -> handler.put("axolotl/variant",
                        ComponentAdapters.lower(Axolotl.Variant.values()[number])));
            }
            case KNOWLEDGE_BOOK -> {
                if (saved.get("Recipes") instanceof List<?>) {
                    handler.put("recipes", new ArrayList<Object>(list("Recipes", String.class)));
                }
            }
            case SHIELD -> {
                with("base-color", String.class, name -> ((ShieldMeta) meta).setBaseColor(DyeColor.valueOf(name)));
                ((BannerMeta) meta).setPatterns(list("patterns", Pattern.class));
            }
            case BANNER -> ((BannerMeta) meta).setPatterns(list("patterns", Pattern.class));
            case FIREWORK -> {
                numbered("power", ((FireworkMeta) meta)::setPower);
                ((FireworkMeta) meta).addEffects(list("firework-effects", FireworkEffect.class));
            }
            case FIREWORK_EFFECT -> with("firework-effect", FireworkEffect.class,
                    ((FireworkEffectMeta) meta)::setEffect);
            case MAP -> {
                numbered("map-id", ((MapMeta) meta)::setMapId);
                with("scaling", Boolean.class, ((MapMeta) meta)::setScaling);
            }
            case BUNDLE -> stacks("items", "bundle_contents");
            case CROSSBOW -> stacks("charged-projectiles", "charged_projectiles");
            case SKULL -> {
                with("skull-owner", PlayerProfile.class, ((SkullMeta) meta)::setPlayerProfile);
                with("skull-owner", String.class, ((SkullMeta) meta)::setOwner);
                with("note_block_sound", String.class, key -> handler.put("note_block_sound", key));
            }
            case BOOK -> ((BookMeta) meta).setPages(list("pages", String.class));
            case BOOK_SIGNED -> book((BookMeta) meta);
            case COMPASS -> compass();
            case POTION -> potion((PotionMeta) meta);
            case UNSPECIFIC -> {
            }
        }
    }

    private void armor(List<String> shown) {
        if (shown.contains("trim") && saved.get("trim") instanceof Map<?, ?> trim) {
            Map<String, Object> nbt = Nbt.compound();
            MetaComponents.put(nbt, "material", trim.get("material"));
            MetaComponents.put(nbt, "pattern", trim.get("pattern"));
            handler.put("trim", nbt);
        }
        if (shown.contains("dyed_color")) {
            with("color", Color.class, color -> handler.put("dyed_color", color.asRGB()));
        }
    }

    private void stacks(String field, String component) {
        List<ItemStack> stacks = list(field, ItemStack.class);
        if (!stacks.isEmpty()) {
            handler.put(component, ComponentAdapters.stacksNbt(stacks));
        }
    }

    private void book(BookMeta book) {
        with("title", String.class, book::setTitle);
        with("author", String.class, book::setAuthor);
        List<String> pages = list("pages", String.class);
        if (!pages.isEmpty()) {
            book.addPages(pages.stream().map(MetaText::saved).toArray(Component[]::new));
        }
        numbered("generation", number -> book.setGeneration(
                GENERATIONS[Math.clamp(number, 0, GENERATIONS.length - 1)]));
        if (Boolean.TRUE.equals(saved.get("resolved"))
                && handler.raw().get("written_book_content") instanceof Map<?, ?> content) {
            Map<String, Object> resolved = Nbt.compound();
            resolved.putAll(MetaComponents.castMap(content));
            resolved.put("resolved", ComponentAdapters.flag(true));
            handler.put("written_book_content", resolved);
        }
    }

    private void compass() {
        Map<String, Object> tracker = Nbt.compound();
        if (saved.get("LodestonePosWorld") instanceof String world && saved.get("LodestonePosX") instanceof Number x
                && saved.get("LodestonePosY") instanceof Number y
                && saved.get("LodestonePosZ") instanceof Number z) {
            Map<String, Object> target = Nbt.compound();
            target.put("dimension", SavedMeta.full(world));
            target.put("pos", new int[] {x.intValue(), y.intValue(), z.intValue()});
            tracker.put("target", target);
        }
        if (Boolean.FALSE.equals(saved.get("LodestoneTracked"))) {
            tracker.put("tracked", ComponentAdapters.flag(false));
        }
        if (!tracker.isEmpty() || saved.containsKey("LodestoneTracked")) {
            handler.put("lodestone_tracker", tracker);
        }
    }

    private void potion(PotionMeta potion) {
        with("potion-type", String.class, name -> {
            NamespacedKey key = NamespacedKey.fromString(name.toLowerCase(Locale.ROOT));
            potion.setBasePotionType(key == null ? null : Registry.POTION.get(key));
        });
        with("custom-color", Color.class, potion::setColor);
        list("custom-effects", PotionEffect.class).forEach(effect -> potion.addCustomEffect(effect, true));
        with("custom-name", String.class, potion::setCustomPotionName);
    }

    private void fish(TropicalFishBucketMeta fish) {
        // One number held the pattern with both colors.
        numbered("fish-variant", variant -> {
            TropicalFish.Pattern[] patterns = TropicalFish.Pattern.values();
            int pattern = (variant & 0xFF) * (patterns.length / 2) + (variant >> 8 & 0xFF);
            DyeColor[] colors = DyeColor.values();
            fish.setPattern(patterns[Math.min(pattern, patterns.length - 1)]);
            fish.setBodyColor(colors[(variant >> 16 & 0xFF) % colors.length]);
            fish.setPatternColor(colors[(variant >>> 24) % colors.length]);
        });
        with("fish-base-color", String.class, name -> fish.setBodyColor(DyeColor.valueOf(name)));
        with("fish-pattern", String.class, name -> fish.setPattern(TropicalFish.Pattern.valueOf(name)));
        with("fish-pattern-color", String.class, name -> fish.setPatternColor(DyeColor.valueOf(name)));
    }
}
