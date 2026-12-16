package dev.magnetite.bridge.registry;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import io.papermc.paper.enchantments.EnchantmentRarity;
import io.papermc.paper.registry.RegistryKey;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.NamespacedKey;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.enchantments.EnchantmentTarget;
import org.bukkit.entity.EntityCategory;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;
import org.jspecify.annotations.Nullable;

/** Enchantment registry entry. */
@SuppressWarnings({"deprecation", "removal"})
final class KeyedEnchantment extends Enchantment {

    private static final String NO_SIMPLE_DAMAGE = "Enchantments are based on complex effect maps since 1.21, "
            + "cannot compute a simple damage increase";
    private static final Map<String, String> LEGACY_NAMES = Map.ofEntries(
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

    private final NamespacedKey key;

    KeyedEnchantment(NamespacedKey key) {
        this.key = key;
    }

    private JsonObject data() {
        return EntryData.of("enchantment", key);
    }

    private int number(String field, int fallback) {
        JsonElement value = data().get(field);
        return value == null ? fallback : value.getAsInt();
    }

    // A cost grows by a fixed step for each level above the first.
    private int cost(String field, int level) {
        JsonElement cost = data().get(field);
        if (cost == null) {
            return 0;
        }
        JsonObject parts = cost.getAsJsonObject();
        return parts.get("base").getAsInt() + parts.get("per_level_above_first").getAsInt() * (level - 1);
    }

    private boolean tagged(String tag) {
        return RegistryElements.is(this, TagKey.create(RegistryKey.ENCHANTMENT, NamespacedKey.minecraft(tag)));
    }

    private static boolean excludes(Enchantment holder, Enchantment other) {
        return holder.getExclusiveWith().contains(TypedKey.create(RegistryKey.ENCHANTMENT, other.getKey()));
    }

    @Override
    public NamespacedKey getKey() {
        return key;
    }

    @Override
    public boolean is(TypedKey<Enchantment> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(Key type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public boolean is(TagKey<Enchantment> type) {
        return RegistryElements.is(this, type);
    }

    @Override
    public String translationKey() {
        return description() instanceof TranslatableComponent text ? text.key()
                : "enchantment." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public String getName() {
        String path = key.getKey();
        return key.getNamespace().equals(NamespacedKey.MINECRAFT)
                ? LEGACY_NAMES.getOrDefault(path, path.toUpperCase(Locale.ROOT)) : key.toString();
    }

    @Override
    public int getMaxLevel() {
        return number("max_level", 1);
    }

    @Override
    public int getStartLevel() {
        return 1;
    }

    @Override
    public EnchantmentTarget getItemTarget() {
        throw new UnsupportedOperationException("Method no longer applicable. Use Tags instead.");
    }

    @Override
    public boolean isTreasure() {
        return tagged("treasure");
    }

    @Override
    public boolean isCursed() {
        return tagged("curse");
    }

    @Override
    public boolean conflictsWith(Enchantment other) {
        return other == this || excludes(this, other) || excludes(other, this);
    }

    @Override
    public boolean canEnchantItem(ItemStack item) {
        ItemType type = item.getType().asItemType();
        return type != null && getSupportedItems().contains(TypedKey.create(RegistryKey.ITEM, type.getKey()));
    }

    @Override
    public Component displayName(int level) {
        Component name = description().colorIfAbsent(isCursed() ? NamedTextColor.RED : NamedTextColor.GRAY);
        if (level == 1 && getMaxLevel() == 1) {
            return name;
        }
        return name.append(Component.space()).append(Component.translatable("enchantment.level." + level));
    }

    @Override
    public boolean isTradeable() {
        return tagged("tradeable");
    }

    @Override
    public boolean isDiscoverable() {
        return tagged("in_enchanting_table") || tagged("on_random_loot") || tagged("on_mob_spawn_equipment")
                || tagged("tradeable") || tagged("on_traded_equipment");
    }

    @Override
    public int getMinModifiedCost(int level) {
        return cost("min_cost", level);
    }

    @Override
    public int getMaxModifiedCost(int level) {
        return cost("max_cost", level);
    }

    @Override
    public int getAnvilCost() {
        return number("anvil_cost", 0);
    }

    @Override
    public EnchantmentRarity getRarity() {
        throw new UnsupportedOperationException("Enchantments don't have a rarity anymore in 1.20.5+.");
    }

    @Override
    public float getDamageIncrease(int level, EntityCategory entityCategory) {
        throw new UnsupportedOperationException(NO_SIMPLE_DAMAGE);
    }

    @Override
    public float getDamageIncrease(int level, EntityType entityType) {
        throw new UnsupportedOperationException(NO_SIMPLE_DAMAGE);
    }

    @Override
    public Set<EquipmentSlotGroup> getActiveSlotGroups() {
        Set<EquipmentSlotGroup> groups = new LinkedHashSet<>();
        JsonElement slots = data().get("slots");
        if (slots != null) {
            for (JsonElement slot : slots.getAsJsonArray()) {
                EquipmentSlotGroup group = EquipmentSlotGroup.getByName(slot.getAsString());
                if (group != null) {
                    groups.add(group);
                }
            }
        }
        return Collections.unmodifiableSet(groups);
    }

    @Override
    public Component description() {
        Component text = ProxyFacts.text(data(), "description");
        return text != null ? text
                : Component.translatable("enchantment." + key.getNamespace() + "." + key.getKey());
    }

    @Override
    public RegistryKeySet<ItemType> getSupportedItems() {
        return EntryData.keySet(RegistryKey.ITEM, data().get("supported_items"));
    }

    @Override
    public @Nullable RegistryKeySet<ItemType> getPrimaryItems() {
        JsonElement items = data().get("primary_items");
        return items == null ? null : EntryData.keySet(RegistryKey.ITEM, items);
    }

    @Override
    public int getWeight() {
        return number("weight", 1);
    }

    @Override
    public RegistryKeySet<Enchantment> getExclusiveWith() {
        return EntryData.keySet(RegistryKey.ENCHANTMENT, data().get("exclusive_set"));
    }

    @Override
    public String toString() {
        return "Enchantment[" + key + "]";
    }
}
