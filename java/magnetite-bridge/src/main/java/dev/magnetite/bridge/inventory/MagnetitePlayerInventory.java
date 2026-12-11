package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.base.AbstractPlayerInventory;
import java.util.HashMap;
import java.util.List;
import java.util.ListIterator;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.entity.HumanEntity;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** A live mirror of the Rust player container whose slot order matches Bukkit. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetitePlayerInventory extends AbstractPlayerInventory {

    private static final int STORAGE = 36;
    private static final int BOOTS = 36;
    private static final int LEGGINGS = 37;
    private static final int CHESTPLATE = 38;
    private static final int HELMET = 39;
    private static final int OFF_HAND = 40;
    private static final int SIZE = 41;

    private final SlotStore store;
    private final HumanEntity holder;
    private final int player;
    // Version 1 fallback for the selected hotbar slot.
    private volatile int heldSlot;

    /** Creates the inventory of a player. */
    public MagnetitePlayerInventory(HumanEntity holder, int player) {
        this.holder = holder;
        this.player = player;
        this.store = new SlotStore(SIZE, new ContainerMirror(player, Abi.CONTAINER_PLAYER));
    }

    private static ItemStack orAir(@Nullable ItemStack stack) {
        return stack != null ? stack : ItemStack.empty();
    }

    @Override
    public int getSize() {
        return SIZE;
    }

    @Override
    public int getMaxStackSize() {
        return store.maxStack();
    }

    @Override
    public void setMaxStackSize(int size) {
        store.maxStack(size);
    }

    @Override
    public @Nullable ItemStack getItem(int index) {
        return store.get(index);
    }

    @Override
    public void setItem(int index, @Nullable ItemStack item) {
        store.set(index, item);
    }

    @Override
    public HashMap<Integer, ItemStack> addItem(ItemStack... items) {
        return store.add(STORAGE, items);
    }

    @Override
    public HashMap<Integer, ItemStack> removeItem(ItemStack... items) {
        return store.removeSimilar(items);
    }

    @Override
    public HashMap<Integer, ItemStack> removeItemAnySlot(ItemStack... items) {
        return store.removeSimilar(items);
    }

    @Override
    public @Nullable ItemStack[] getContents() {
        return store.contents(0, SIZE);
    }

    @Override
    public void setContents(@Nullable ItemStack[] items) {
        store.setContents(0, SIZE, items);
    }

    @Override
    public @Nullable ItemStack[] getStorageContents() {
        return store.contents(0, STORAGE);
    }

    @Override
    public void setStorageContents(@Nullable ItemStack[] items) {
        store.setContents(0, STORAGE, items);
    }

    @Override
    public @Nullable ItemStack[] getArmorContents() {
        return store.contents(BOOTS, HELMET + 1);
    }

    @Override
    public void setArmorContents(@Nullable ItemStack[] items) {
        store.setContents(BOOTS, HELMET + 1, items);
    }

    @Override
    public @Nullable ItemStack[] getExtraContents() {
        return store.contents(OFF_HAND, SIZE);
    }

    @Override
    public void setExtraContents(@Nullable ItemStack[] items) {
        store.setContents(OFF_HAND, SIZE, items);
    }

    @Override
    public @Nullable ItemStack getHelmet() {
        return store.get(HELMET);
    }

    @Override
    public void setHelmet(@Nullable ItemStack item) {
        store.set(HELMET, item);
    }

    @Override
    public @Nullable ItemStack getChestplate() {
        return store.get(CHESTPLATE);
    }

    @Override
    public void setChestplate(@Nullable ItemStack item) {
        store.set(CHESTPLATE, item);
    }

    @Override
    public @Nullable ItemStack getLeggings() {
        return store.get(LEGGINGS);
    }

    @Override
    public void setLeggings(@Nullable ItemStack item) {
        store.set(LEGGINGS, item);
    }

    @Override
    public @Nullable ItemStack getBoots() {
        return store.get(BOOTS);
    }

    @Override
    public void setBoots(@Nullable ItemStack item) {
        store.set(BOOTS, item);
    }

    @Override
    public ItemStack getItemInMainHand() {
        return orAir(store.get(getHeldItemSlot()));
    }

    @Override
    public void setItemInMainHand(@Nullable ItemStack item) {
        store.set(getHeldItemSlot(), item);
    }

    @Override
    public ItemStack getItemInOffHand() {
        return orAir(store.get(OFF_HAND));
    }

    @Override
    public void setItemInOffHand(@Nullable ItemStack item) {
        store.set(OFF_HAND, item);
    }

    @Override
    public ItemStack getItemInHand() {
        return getItemInMainHand();
    }

    @Override
    public void setItemInHand(@Nullable ItemStack stack) {
        setItemInMainHand(stack);
    }

    @Override
    public int getHeldItemSlot() {
        long[] state = Native.playerState(player);
        if (state != null) {
            long slot = state[Abi.STATE_HELD_SLOT];
            if (slot >= 0 && slot <= 8) {
                return (int) slot;
            }
        }
        return heldSlot;
    }

    @Override
    public void setHeldItemSlot(int slot) {
        if (slot < 0 || slot > 8) {
            throw new IllegalArgumentException("Slot is not between 0 and 8 inclusive");
        }
        heldSlot = slot;
        Native.setPlayerState(player, Abi.STATE_HELD_SLOT, slot);
    }

    private int slotOf(EquipmentSlot slot) {
        return switch (slot) {
            case HAND -> getHeldItemSlot();
            case OFF_HAND -> OFF_HAND;
            case FEET -> BOOTS;
            case LEGS -> LEGGINGS;
            case CHEST -> CHESTPLATE;
            case HEAD -> HELMET;
            default -> throw new IllegalArgumentException("Players have no " + slot + " slot");
        };
    }

    @Override
    public ItemStack getItem(EquipmentSlot slot) {
        return orAir(store.get(slotOf(slot)));
    }

    @Override
    public void setItem(EquipmentSlot slot, @Nullable ItemStack item) {
        store.set(slotOf(slot), item);
    }

    @Override
    public boolean contains(Material material) {
        return store.contains(material, 1);
    }

    @Override
    public boolean contains(@Nullable ItemStack item) {
        return item != null && store.countEqual(item) > 0;
    }

    @Override
    public boolean contains(Material material, int amount) {
        return amount <= 0 || store.contains(material, amount);
    }

    @Override
    public boolean contains(@Nullable ItemStack item, int amount) {
        return item != null && (amount <= 0 || store.countEqual(item) >= amount);
    }

    @Override
    public boolean containsAtLeast(@Nullable ItemStack item, int amount) {
        return item != null && (amount <= 0 || store.containsSimilar(item, amount));
    }

    @Override
    public HashMap<Integer, ? extends ItemStack> all(Material material) {
        return store.all(material);
    }

    @Override
    public HashMap<Integer, ? extends ItemStack> all(@Nullable ItemStack item) {
        return store.all(item);
    }

    @Override
    public int first(Material material) {
        return store.first(material);
    }

    @Override
    public int first(ItemStack item) {
        return store.first(item, true);
    }

    @Override
    public int firstEmpty() {
        return store.firstEmpty(STORAGE);
    }

    @Override
    public boolean isEmpty() {
        return store.isEmpty();
    }

    @Override
    public void remove(Material material) {
        store.remove(material);
    }

    @Override
    public void remove(ItemStack item) {
        store.remove(item);
    }

    @Override
    public void clear(int index) {
        store.set(index, null);
    }

    @Override
    public void clear() {
        store.clear();
    }

    @Override
    public int close() {
        return 0;
    }

    @Override
    public List<HumanEntity> getViewers() {
        return List.of();
    }

    @Override
    public InventoryType getType() {
        return InventoryType.PLAYER;
    }

    @Override
    public HumanEntity getHolder() {
        return holder;
    }

    @Override
    public HumanEntity getHolder(boolean useSnapshot) {
        return holder;
    }

    @Override
    public ListIterator<ItemStack> iterator() {
        return store.iterator(0);
    }

    @Override
    public ListIterator<ItemStack> iterator(int index) {
        return store.iterator(index < 0 ? index + SIZE + 1 : index);
    }

    @Override
    public Location getLocation() {
        return holder.getLocation();
    }
}
