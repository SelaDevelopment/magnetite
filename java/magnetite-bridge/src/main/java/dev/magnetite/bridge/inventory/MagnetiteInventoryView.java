package dev.magnetite.bridge.inventory;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.server.Text;
import java.util.Objects;
import java.util.concurrent.atomic.AtomicInteger;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.serializer.legacy.LegacyComponentSerializer;
import org.bukkit.GameMode;
import org.bukkit.entity.HumanEntity;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MenuType;
import org.jspecify.annotations.Nullable;

/** The open menu of a player. */
@SuppressWarnings({"deprecation", "removal"})
public class MagnetiteInventoryView implements InventoryView {

    private static final AtomicInteger TOKENS = new AtomicInteger();
    private static final int OP_TITLE = 15;

    private final HumanEntity player;
    private final Inventory top;
    private final Inventory bottom;
    private Component title;
    private final Component original;
    private final @Nullable MenuType menuType;
    /** Number Rust echoes for the menu this view opens. */
    final int token = TOKENS.incrementAndGet();
    /** Window id of the Rust menu this view shows. */
    volatile int window;
    /** Tick the open of this view was queued. */
    volatile long queued = -1;

    /** Creates a view. */
    public MagnetiteInventoryView(HumanEntity player, Inventory top, Inventory bottom, Component title) {
        this(player, top, bottom, title, null);
    }

    /** Tells whether this view shows the open menu of a record. */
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
        InventoryType type = top.getType();
        return type == InventoryType.CRAFTING && player.getGameMode() == GameMode.CREATIVE
                ? InventoryType.CREATIVE : type;
    }

    @Override
    public void setItem(int slot, @Nullable ItemStack item) {
        Inventory inv = getInventory(slot);
        if (inv != null) {
            inv.setItem(convertSlot(slot), item);
        } else if (item != null && !item.isEmpty()) {
            player.dropItem(item, false, null);
        }
    }

    @Override
    public @Nullable ItemStack getItem(int slot) {
        Inventory inv = getInventory(slot);
        if (inv == null) {
            return null;
        }
        int shown = shownSlots();
        if (slot >= shown) {
            throw new IndexOutOfBoundsException("Index " + slot + " out of bounds for length " + shown);
        }
        return Objects.requireNonNullElseGet(inv.getItem(convertSlot(slot)), ItemStack::empty);
    }

    // Slots of the window with the ones of the player.
    private int shownSlots() {
        return switch (top.getType()) {
            case LECTERN -> 1;
            case CRAFTING -> top.getSize() + 41;
            default -> top.getSize() + 36;
        };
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
        // The bottom part lists main rows first.
        int i = rawSlot - n;
        if (top.getType() == InventoryType.CRAFTING) {
            // Armor comes before them and the off hand after them.
            if (i < 4) {
                return 39 - i;
            }
            if (i > 39) {
                return i;
            }
            i -= 4;
        }
        return i < 27 ? i + 9 : i - 27;
    }

    @Override
    public InventoryType.SlotType getSlotType(int slot) {
        if (slot < 0) {
            return InventoryType.SlotType.OUTSIDE;
        }
        InventoryType type = getType();
        if (slot < top.getSize()) {
            return ownSlot(type, slot);
        }
        if (type == InventoryType.CRAFTING && slot < 9) {
            return InventoryType.SlotType.ARMOR;
        }
        if (type == InventoryType.CRAFTER && slot == 45) {
            return InventoryType.SlotType.RESULT;
        }
        // The armor and off hand slots of the player count below most menus.
        int hotbar = type == InventoryType.CRAFTING || type == InventoryType.CRAFTER ? 36
                : top.getSize() + getBottomInventory().getSize() - 14;
        return slot >= hotbar ? InventoryType.SlotType.QUICKBAR : InventoryType.SlotType.CONTAINER;
    }

    // What a slot of the top part is for.
    private static InventoryType.SlotType ownSlot(InventoryType type, int slot) {
        int result = switch (type) {
            case WORKBENCH, CRAFTING -> 0;
            case STONECUTTER -> 1;
            case FURNACE, BLAST_FURNACE, SMOKER, ANVIL, CARTOGRAPHY, GRINDSTONE, MERCHANT -> 2;
            case LOOM, SMITHING, SMITHING_NEW -> 3;
            case BREWING, ENCHANTING, BEACON -> -1;
            default -> -2;
        };
        int fuel = switch (type) {
            case FURNACE, BLAST_FURNACE, SMOKER -> 1;
            case BREWING -> 3;
            default -> -1;
        };
        if (result == -2) {
            return InventoryType.SlotType.CONTAINER;
        }
        if (slot == result) {
            return InventoryType.SlotType.RESULT;
        }
        return slot == fuel ? InventoryType.SlotType.FUEL : InventoryType.SlotType.CRAFTING;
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
        return top.getSize() + bottom.getSize();
    }

    @Override
    public boolean setProperty(Property prop, int value) {
        return player.setWindowProperty(prop, value);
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
        Preconditions.checkArgument(title != null, "Title cannot be null");
        Preconditions.checkArgument(top.getType().isCreatable(),
                "Only creatable inventories can have their title changed");
        this.title = LegacyComponentSerializer.legacySection().deserialize(title);
        if (player instanceof MagnetitePlayer p && p.isOnline() && (window != 0 || queued >= 0)) {
            Native.playerMenu(p.id(), OP_TITLE, new Wire.Writer().i32(window != 0 ? window : -token)
                    .text(Text.toJson(this.title)).toBytes());
        }
    }

    @Override
    public @Nullable MenuType getMenuType() {
        return menuType;
    }
}
