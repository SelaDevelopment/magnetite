package dev.magnetite.bridge.entity;

import org.bukkit.entity.Entity;
import org.bukkit.inventory.EntityEquipment;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.PlayerInventory;
import org.jspecify.annotations.Nullable;

/** A player equipment backed by its inventory, drop chance calls throw like Paper. */
@SuppressWarnings("deprecation")
record PlayerEquipment(MagnetitePlayer player, PlayerInventory inventory) implements EntityEquipment {

    private static UnsupportedOperationException noDropChance() {
        return new UnsupportedOperationException("Cannot get or set drop chance for a player");
    }

    @Override
    public void setItem(EquipmentSlot slot, @Nullable ItemStack item) {
        inventory.setItem(slot, item);
    }

    @Override
    public void setItem(EquipmentSlot slot, @Nullable ItemStack item, boolean silent) {
        inventory.setItem(slot, item);
    }

    @Override
    public ItemStack getItem(EquipmentSlot slot) {
        return inventory.getItem(slot);
    }

    @Override
    public ItemStack getItemInMainHand() {
        return inventory.getItemInMainHand();
    }

    @Override
    public void setItemInMainHand(@Nullable ItemStack item) {
        inventory.setItemInMainHand(item);
    }

    @Override
    public void setItemInMainHand(@Nullable ItemStack item, boolean silent) {
        inventory.setItemInMainHand(item);
    }

    @Override
    public ItemStack getItemInOffHand() {
        return inventory.getItemInOffHand();
    }

    @Override
    public void setItemInOffHand(@Nullable ItemStack item) {
        inventory.setItemInOffHand(item);
    }

    @Override
    public void setItemInOffHand(@Nullable ItemStack item, boolean silent) {
        inventory.setItemInOffHand(item);
    }

    @Override
    public ItemStack getItemInHand() {
        return inventory.getItemInMainHand();
    }

    @Override
    public void setItemInHand(@Nullable ItemStack stack) {
        inventory.setItemInMainHand(stack);
    }

    @Override
    public ItemStack getHelmet() {
        return getItem(EquipmentSlot.HEAD);
    }

    @Override
    public void setHelmet(@Nullable ItemStack helmet) {
        setItem(EquipmentSlot.HEAD, helmet);
    }

    @Override
    public void setHelmet(@Nullable ItemStack helmet, boolean silent) {
        setItem(EquipmentSlot.HEAD, helmet);
    }

    @Override
    public ItemStack getChestplate() {
        return getItem(EquipmentSlot.CHEST);
    }

    @Override
    public void setChestplate(@Nullable ItemStack chestplate) {
        setItem(EquipmentSlot.CHEST, chestplate);
    }

    @Override
    public void setChestplate(@Nullable ItemStack chestplate, boolean silent) {
        setItem(EquipmentSlot.CHEST, chestplate);
    }

    @Override
    public ItemStack getLeggings() {
        return getItem(EquipmentSlot.LEGS);
    }

    @Override
    public void setLeggings(@Nullable ItemStack leggings) {
        setItem(EquipmentSlot.LEGS, leggings);
    }

    @Override
    public void setLeggings(@Nullable ItemStack leggings, boolean silent) {
        setItem(EquipmentSlot.LEGS, leggings);
    }

    @Override
    public ItemStack getBoots() {
        return getItem(EquipmentSlot.FEET);
    }

    @Override
    public void setBoots(@Nullable ItemStack boots) {
        setItem(EquipmentSlot.FEET, boots);
    }

    @Override
    public void setBoots(@Nullable ItemStack boots, boolean silent) {
        setItem(EquipmentSlot.FEET, boots);
    }

    @Override
    public ItemStack[] getArmorContents() {
        return inventory.getArmorContents();
    }

    @Override
    public void setArmorContents(ItemStack[] items) {
        inventory.setArmorContents(items);
    }

    // Like CraftBukkit, clearing equipment clears the armor and both hands.
    @Override
    public void clear() {
        for (EquipmentSlot slot : new EquipmentSlot[] {EquipmentSlot.HAND, EquipmentSlot.OFF_HAND,
            EquipmentSlot.FEET, EquipmentSlot.LEGS, EquipmentSlot.CHEST, EquipmentSlot.HEAD}) {
            setItem(slot, null);
        }
    }

    @Override
    public float getItemInHandDropChance() {
        throw noDropChance();
    }

    @Override
    public void setItemInHandDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public float getItemInMainHandDropChance() {
        throw noDropChance();
    }

    @Override
    public void setItemInMainHandDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public float getItemInOffHandDropChance() {
        throw noDropChance();
    }

    @Override
    public void setItemInOffHandDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public float getHelmetDropChance() {
        throw noDropChance();
    }

    @Override
    public void setHelmetDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public float getChestplateDropChance() {
        throw noDropChance();
    }

    @Override
    public void setChestplateDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public float getLeggingsDropChance() {
        throw noDropChance();
    }

    @Override
    public void setLeggingsDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public float getBootsDropChance() {
        throw noDropChance();
    }

    @Override
    public void setBootsDropChance(float chance) {
        throw noDropChance();
    }

    @Override
    public Entity getHolder() {
        return player;
    }

    @Override
    public float getDropChance(EquipmentSlot slot) {
        throw noDropChance();
    }

    @Override
    public void setDropChance(EquipmentSlot slot, float chance) {
        throw noDropChance();
    }
}
