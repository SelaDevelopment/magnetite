package dev.magnetite.bridge.inventory;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.base.AbstractInventory;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.ListIterator;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.block.Block;
import org.bukkit.block.BlockState;
import org.bukkit.entity.Entity;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** An inventory held in Java. */
public sealed class MagnetiteInventory extends AbstractInventory permits DoubleChestSlots {

    private final SlotStore store;
    private final InventoryType type;
    private final @Nullable InventoryHolder holder;
    // The container block of an inventory without a holder.
    private final @Nullable Block block;
    private final @Nullable PluginMenu menu;
    // The block an ender chest is open from.
    private volatile @Nullable Block lid;
    private Component title = Component.empty();

    /** Creates an inventory. */
    public MagnetiteInventory(@Nullable InventoryHolder holder, InventoryType type, int size) {
        this(holder, type, size, null);
    }

    /** Creates a plugin menu that clients can view. */
    public MagnetiteInventory(@Nullable InventoryHolder holder, InventoryType type, int size,
            @Nullable Component title) {
        this.menu = new PluginMenu(size);
        this.store = new SlotStore(size, menu);
        this.type = type;
        this.holder = holder;
        this.block = null;
        if (title != null) {
            this.title = title;
        }
    }

    MagnetiteInventory(@Nullable InventoryHolder holder, InventoryType type, SlotStore store) {
        this.store = store;
        this.type = type;
        this.holder = holder;
        this.block = null;
        this.menu = null;
    }

    /** Creates the inventory of a block whose state is only read when asked for. */
    MagnetiteInventory(Block block, InventoryType type, SlotStore store) {
        this.store = store;
        this.type = type;
        this.holder = null;
        this.block = block;
        this.menu = null;
    }

    /** Returns the viewer link of a plugin menu. */
    public @Nullable PluginMenu menu() {
        return menu;
    }

    /** Returns the window title. */
    public Component title() {
        return title;
    }

    /** Sends this plugin menu to a player. */
    public void openFor(int player, String titleJson) {
        openFor(player, titleJson, PluginMenu.code(type, store.size()));
    }

    /** Sends this plugin menu to a player as the menu of a code. */
    public void openFor(int player, String titleJson, int code) {
        PluginMenu m = menu;
        if (m == null) {
            throw new UnsupportedOperationException("Only plugin made inventories can be opened");
        }
        int size = store.size();
        byte[][] contents = new byte[size][];
        ItemStack[] items = store.contents(0, size);
        for (int i = 0; i < size; i++) {
            contents[i] = ItemCodec.encode(items[i]);
        }
        m.open(player, code, titleJson, contents);
    }

    /** Creates the ender chest of a player. */
    public static MagnetiteInventory enderChest(InventoryHolder holder, int player) {
        return new MagnetiteInventory(holder, InventoryType.ENDER_CHEST,
                new SlotStore(InventoryType.ENDER_CHEST.getDefaultSize(), new ContainerMirror(player, Abi.CONTAINER_ENDER_CHEST)));
    }

    @Override
    public int getSize() {
        return store.size();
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
        return store.add(store.size(), items);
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
        return store.contents(0, store.size());
    }

    @Override
    public void setContents(@Nullable ItemStack[] items) {
        store.setContents(0, store.size(), items);
    }

    @Override
    public @Nullable ItemStack[] getStorageContents() {
        return getContents();
    }

    @Override
    public void setStorageContents(@Nullable ItemStack[] items) {
        setContents(items);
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
        return store.firstEmpty(store.size());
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
        PluginMenu m = menu;
        if (m == null) {
            return 0;
        }
        int n = m.viewers().size();
        for (int viewer : List.copyOf(m.viewers())) {
            m.close(viewer);
        }
        return n;
    }

    @Override
    public List<HumanEntity> getViewers() {
        PluginMenu m = menu;
        if (m == null || m.viewers().isEmpty()) {
            return List.of();
        }
        List<HumanEntity> out = new ArrayList<>();
        for (Player p : Bukkit.getOnlinePlayers()) {
            if (m.viewers().contains(p.getEntityId())) {
                out.add(p);
            }
        }
        return out;
    }

    @Override
    public InventoryType getType() {
        return type;
    }

    @Override
    public @Nullable InventoryHolder getHolder() {
        return getHolder(true);
    }

    @Override
    public @Nullable InventoryHolder getHolder(boolean useSnapshot) {
        return block != null && block.getState(useSnapshot) instanceof InventoryHolder found ? found : holder;
    }

    @Override
    public ListIterator<ItemStack> iterator() {
        return store.iterator(0);
    }

    @Override
    public ListIterator<ItemStack> iterator(int index) {
        return store.iterator(index < 0 ? index + store.size() + 1 : index);
    }

    /** Sets the block an ender chest is open from. */
    public void openedFrom(@Nullable Block from) {
        lid = from;
    }

    @Override
    public @Nullable Location getLocation() {
        // An inventory a plugin made is nowhere.
        if (menu != null) {
            return null;
        }
        Block at = type == InventoryType.ENDER_CHEST ? lid : block;
        if (at != null) {
            return at.getLocation();
        }
        if (type == InventoryType.ENDER_CHEST) {
            return null;
        }
        return switch (holder) {
            case Entity entity -> entity.getLocation();
            case BlockState state when state.isPlaced() -> state.getLocation();
            case null, default -> null;
        };
    }
}
