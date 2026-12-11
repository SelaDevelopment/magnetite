package dev.magnetite.bridge.inventory;

import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import org.bukkit.entity.HumanEntity;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MenuType;
import org.jspecify.annotations.Nullable;

/** The open menu of a player, a top inventory over the player inventory. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetiteInventoryView implements InventoryView {

    private final HumanEntity player;
    private final Inventory top;
    private final Inventory bottom;
    private Component title;
    private final Component original;

    /** Creates a view. */
    public MagnetiteInventoryView(HumanEntity player, Inventory top, Inventory bottom, Component title) {
        this.player = player;
        this.top = top;
        this.bottom = bottom;
        this.title = title;
        this.original = title;
    }

    @Override
    public Inventory getTopInventory() {
        return top;
    }

    @Override
    public Inventory getBottomInventory() {
        return bottom;
    }

    @Override
    public HumanEntity getPlayer() {
        return player;
    }

    @Override
    public InventoryType getType() {
        return top.getType();
    }

    @Override
    public void setItem(int slot, @Nullable ItemStack item) {
        Inventory inv = getInventory(slot);
        if (inv != null) {
            inv.setItem(convertSlot(slot), item);
        }
    }

    @Override
    public @Nullable ItemStack getItem(int slot) {
        Inventory inv = getInventory(slot);
        return inv == null ? null : inv.getItem(convertSlot(slot));
    }

    @Override
    public void setCursor(@Nullable ItemStack item) {
        player.setItemOnCursor(item);
    }

    @Override
    public ItemStack getCursor() {
        return player.getItemOnCursor();
    }

    @Override
    public @Nullable Inventory getInventory(int rawSlot) {
        if (rawSlot < 0) {
            return null;
        }
        return rawSlot < top.getSize() ? top : bottom;
    }

    @Override
    public int convertSlot(int rawSlot) {
        int n = top.getSize();
        if (rawSlot < n) {
            return rawSlot;
        }
        // The bottom part lists main rows first, then the hotbar, like the client menu.
        int i = rawSlot - n;
        return i < 27 ? i + 9 : i - 27;
    }

    @Override
    public InventoryType.SlotType getSlotType(int slot) {
        if (slot < 0) {
            return InventoryType.SlotType.OUTSIDE;
        }
        if (slot < top.getSize()) {
            return InventoryType.SlotType.CONTAINER;
        }
        return slot - top.getSize() >= 27 ? InventoryType.SlotType.QUICKBAR : InventoryType.SlotType.CONTAINER;
    }

    @Override
    public void open() {
        player.openInventory(this);
    }

    @Override
    public void close() {
        player.closeInventory();
    }

    @Override
    public int countSlots() {
        return top.getSize() + 36;
    }

    @Override
    public boolean setProperty(Property prop, int value) {
        return false;
    }

    @Override
    public Component title() {
        return title;
    }

    @Override
    public String getTitle() {
        return LegacyComponentSerializer.legacySection().serialize(title);
    }

    @Override
    public String getOriginalTitle() {
        return LegacyComponentSerializer.legacySection().serialize(original);
    }

    @Override
    public void setTitle(String title) {
        this.title = LegacyComponentSerializer.legacySection().deserialize(title);
    }

    @Override
    public @Nullable MenuType getMenuType() {
        return null;
    }
}
