package dev.magnetite.bridge.registry;

import io.papermc.paper.enchantments.EnchantmentRarity;
import io.papermc.paper.registry.TypedKey;
import io.papermc.paper.registry.set.RegistryKeySet;
import io.papermc.paper.registry.tag.TagKey;
import java.util.Set;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import org.bukkit.NamespacedKey;
import org.bukkit.enchantments.Enchantment;
import org.bukkit.enchantments.EnchantmentTarget;
import org.bukkit.entity.EntityCategory;
import org.bukkit.entity.EntityType;
import org.bukkit.inventory.EquipmentSlotGroup;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.ItemType;

/** Enchantment registry entry. Identity only, its game data needs registry facts the ABI does not carry yet. */
@SuppressWarnings({"deprecation", "removal"})
final class KeyedEnchantment extends Enchantment {

    private final NamespacedKey key;

    KeyedEnchantment(NamespacedKey key) {
        this.key = key;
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
        return "enchantment." + key.getNamespace() + "." + key.getKey();
    }

    @Override
    public String getTranslationKey() {
        return translationKey();
    }

    @Override
    public String getName() {
        return KeyedProxy.enumName(key);
    }

    @Override
    public int getMaxLevel() {
        throw Unimplemented.of("Enchantment.getMaxLevel");
    }

    @Override
    public int getStartLevel() {
        return 1;
    }

    @Override
    public EnchantmentTarget getItemTarget() {
        throw Unimplemented.of("Enchantment.getItemTarget");
    }

    @Override
    public boolean isTreasure() {
        throw Unimplemented.of("Enchantment.isTreasure");
    }

    @Override
    public boolean isCursed() {
        return key.getKey().endsWith("_curse");
    }

    @Override
    public boolean conflictsWith(Enchantment other) {
        return other == this;
    }

    @Override
    public boolean canEnchantItem(ItemStack item) {
        throw Unimplemented.of("Enchantment.canEnchantItem");
    }

    @Override
    public Component displayName(int level) {
        return Component.translatable(translationKey());
    }

    @Override
    public boolean isTradeable() {
        throw Unimplemented.of("Enchantment.isTradeable");
    }

    @Override
    public boolean isDiscoverable() {
        throw Unimplemented.of("Enchantment.isDiscoverable");
    }

    @Override
    public int getMinModifiedCost(int level) {
        throw Unimplemented.of("Enchantment.getMinModifiedCost");
    }

    @Override
    public int getMaxModifiedCost(int level) {
        throw Unimplemented.of("Enchantment.getMaxModifiedCost");
    }

    @Override
    public int getAnvilCost() {
        throw Unimplemented.of("Enchantment.getAnvilCost");
    }

    @Override
    public EnchantmentRarity getRarity() {
        throw Unimplemented.of("Enchantment.getRarity");
    }

    @Override
    public float getDamageIncrease(int level, EntityCategory entityCategory) {
        throw Unimplemented.of("Enchantment.getDamageIncrease");
    }

    @Override
    public float getDamageIncrease(int level, EntityType entityType) {
        throw Unimplemented.of("Enchantment.getDamageIncrease");
    }

    @Override
    public Set<EquipmentSlotGroup> getActiveSlotGroups() {
        throw Unimplemented.of("Enchantment.getActiveSlotGroups");
    }

    @Override
    public Component description() {
        return Component.translatable(translationKey());
    }

    @Override
    public RegistryKeySet<ItemType> getSupportedItems() {
        throw Unimplemented.of("Enchantment.getSupportedItems");
    }

    @Override
    public RegistryKeySet<ItemType> getPrimaryItems() {
        throw Unimplemented.of("Enchantment.getPrimaryItems");
    }

    @Override
    public int getWeight() {
        throw Unimplemented.of("Enchantment.getWeight");
    }

    @Override
    public RegistryKeySet<Enchantment> getExclusiveWith() {
        throw Unimplemented.of("Enchantment.getExclusiveWith");
    }

    @Override
    public String toString() {
        return "Enchantment[" + key + "]";
    }
}
