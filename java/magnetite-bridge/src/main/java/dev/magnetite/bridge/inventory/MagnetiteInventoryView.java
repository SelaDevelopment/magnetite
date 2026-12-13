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
public class MagnetiteInventoryView implements InventoryView {

    private static final java.util.concurrent.atomic.AtomicInteger TOKENS = new java.util.concurrent.atomic.AtomicInteger();

    private final HumanEntity player;
    private final Inventory top;
    private final Inventory bottom;
    private Component title;
    private final Component original;
    private final @Nullable MenuType menuType;
    /** Number Rust echoes for the menu this view opens. */
    final int token = TOKENS.incrementAndGet();
    /** Window id of the Rust menu this view shows, zero until it opened. */
    volatile int window;
    /** Tick the open of this view was queued, minus one when not queued. */
    volatile long queued = -1;

    /** Creates a view. */
    public MagnetiteInventoryView(HumanEntity player, Inventory top, Inventory bottom, Component title) {
        this(player, top, bottom, title, null);
    }

    /** Tells whether this view shows the open menu of a record, binding it on first sight. */
    public boolean binds(MenuViews.State state) {
        if (state.window() == 0) {
            return false;
        }
        if (window != 0) {
            return state.window() == window;
        }
        if (state.token() == token) {
            window = state.window();
            return true;
        }
        return false;
    }

    /** Tells whether the open of this view is still on its way to Rust at this tick. */
    public boolean pending(long tick) {
        long at = queued;
        return window == 0 && at >= 0 && tick - at <= 1;
    }

    /** Records that the open of this view was queued at a tick. */
    public void queuedAt(long tick) {
        queued = tick;
    }

    /** Takes the window id of the Rust menu this view shows. */
    public void bind(int window) {
        this.window = window;
    }

    /** Returns the number Rust echoes for the menu this view opens. */
    public int token() {
        return token;
    }

    /** Creates a view that reports a menu type. */
    public MagnetiteInventoryView(HumanEntity player, Inventory top, Inventory bottom, Component title,
            @Nullable MenuType menuType) {
        this.menuType = menuType;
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
        return menuType;
    }
}
