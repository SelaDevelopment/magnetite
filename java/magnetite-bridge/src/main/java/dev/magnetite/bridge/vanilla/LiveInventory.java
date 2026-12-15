package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.inventory.MenuViews;
import java.util.Arrays;
import java.util.function.Predicate;
import java.util.function.Supplier;
import net.minecraft.core.Holder;
import net.minecraft.core.NonNullList;
import net.minecraft.tags.TagKey;
import net.minecraft.util.Prediction;
import net.minecraft.world.Container;
import net.minecraft.world.entity.EntityEquipment;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.StackedItemContents;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;

/** The inventory of a live player, kept level with the one Rust holds. */
final class LiveInventory extends Inventory {

    private static final int SIZE = 41;
    private static final byte[] NOTHING = new byte[0];

    private final LivePlayer owner;
    // What each slot held when both sides last agreed, in the form of Minecraft and of Rust.
    private final byte[][] local = new byte[SIZE][];
    private final byte[][] remote = new byte[SIZE][];
    private int held;

    LiveInventory(LivePlayer owner) {
        super(owner, new EntityEquipment());
        this.owner = owner;
        Arrays.fill(local, NOTHING);
        Arrays.fill(remote, NOTHING);
    }

    /** Runs something that reads many slots, with one exchange before and one after it. */
    synchronized void hold(Runnable work) {
        change(() -> {
            work.run();
            return null;
        });
    }

    private synchronized <T> T change(Supplier<T> work) {
        exchange();
        held++;
        try {
            return work.get();
        } finally {
            held--;
            exchange();
        }
    }

    private synchronized <T> T look(Supplier<T> work) {
        exchange();
        held++;
        try {
            return work.get();
        } finally {
            held--;
        }
    }

    // Sends slots that changed here, then takes the ones Rust changed.
    private void exchange() {
        if (held > 0) {
            return;
        }
        int player = owner.getId();
        for (int i = 0; i < SIZE; i++) {
            byte[] now = Items.bytes(super.getItem(i));
            if (!Arrays.equals(now, local[i])) {
                Native.inventoryWrite(player, Abi.CONTAINER_PLAYER, i, now);
                local[i] = now;
                remote[i] = now;
            }
        }
        byte[][] slots = MenuViews.carriedBy(player);
        for (int i = 0; slots != null && i < SIZE && i < slots.length; i++) {
            if (!Arrays.equals(slots[i], remote[i])) {
                remote[i] = slots[i];
                ItemStack stack = Items.update(super.getItem(i), Items.toMinecraft(slots[i]));
                super.setItem(i, stack);
                local[i] = Items.bytes(stack);
            }
        }
        super.setSelectedSlot(owner.getBukkitEntity().getInventory().getHeldItemSlot());
    }

    @Override
    public ItemStack getItem(int slot) {
        return look(() -> super.getItem(slot));
    }

    @Override
    public void setItem(int slot, ItemStack stack) {
        change(() -> {
            super.setItem(slot, stack);
            return null;
        });
    }

    @Override
    public int getSelectedSlot() {
        return look(super::getSelectedSlot);
    }

    @Override
    public void setSelectedSlot(int slot) {
        super.setSelectedSlot(slot);
        if (held == 0) {
            owner.getBukkitEntity().getInventory().setHeldItemSlot(slot);
        }
    }

    @Override
    public ItemStack getSelectedItem() {
        return look(super::getSelectedItem);
    }

    @Override
    public ItemStack setSelectedItem(ItemStack stack) {
        return change(() -> super.setSelectedItem(stack));
    }

    @Override
    public NonNullList<ItemStack> getNonEquipmentItems() {
        return look(super::getNonEquipmentItems);
    }

    @Override
    public int getFreeSlot() {
        return look(super::getFreeSlot);
    }

    @Override
    public int findSlotMatchingItem(ItemStack stack) {
        return look(() -> super.findSlotMatchingItem(stack));
    }

    @Override
    public int findSlotMatchingCraftingIngredient(Holder<Item> item, ItemStack existing) {
        return look(() -> super.findSlotMatchingCraftingIngredient(item, existing));
    }

    @Override
    public int getSlotWithRemainingSpace(ItemStack stack) {
        return look(() -> super.getSlotWithRemainingSpace(stack));
    }

    @Override
    public int clearOrCountMatchingItems(Predicate<ItemStack> test, boolean count, int most, Container grid) {
        return change(() -> super.clearOrCountMatchingItems(test, count, most, grid));
    }

    @Override
    public boolean add(ItemStack stack) {
        return change(() -> super.add(stack));
    }

    @Override
    public boolean add(int slot, ItemStack stack) {
        return change(() -> super.add(slot, stack));
    }

    @Override
    public void placeItemBackInInventory(ItemStack stack, boolean send, Prediction prediction) {
        hold(() -> super.placeItemBackInInventory(stack, send, prediction));
    }

    @Override
    public ItemStack removeItem(int slot, int count) {
        return change(() -> super.removeItem(slot, count));
    }

    @Override
    public void removeItem(ItemStack stack) {
        hold(() -> super.removeItem(stack));
    }

    @Override
    public ItemStack removeItemNoUpdate(int slot) {
        return change(() -> super.removeItemNoUpdate(slot));
    }

    @Override
    public ItemStack removeFromSelected(boolean all) {
        return change(() -> super.removeFromSelected(all));
    }

    @Override
    public boolean isEmpty() {
        return look(super::isEmpty);
    }

    @Override
    public boolean contains(ItemStack stack) {
        return look(() -> super.contains(stack));
    }

    @Override
    public boolean contains(TagKey<Item> tag) {
        return look(() -> super.contains(tag));
    }

    @Override
    public boolean contains(Predicate<ItemStack> test) {
        return look(() -> super.contains(test));
    }

    @Override
    public void replaceWith(Inventory other) {
        hold(() -> super.replaceWith(other));
    }

    @Override
    public void clearContent() {
        hold(super::clearContent);
    }

    @Override
    public void fillStackedContents(StackedItemContents contents) {
        hold(() -> super.fillStackedContents(contents));
    }

    @Override
    public void setChanged() {
        super.setChanged();
        exchange();
    }

    @Override
    public void tick() {
        // Rust ticks the items.
    }
}
