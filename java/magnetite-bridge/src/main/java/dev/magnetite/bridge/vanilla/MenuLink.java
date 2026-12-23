package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.inventory.MenuBacking;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import io.papermc.paper.adventure.PaperAdventure;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Objects;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.HashedStack;
import net.minecraft.network.chat.Component;
import net.minecraft.world.Container;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.AnvilMenu;
import net.minecraft.world.inventory.ContainerSynchronizer;
import net.minecraft.world.inventory.InventoryMenu;
import net.minecraft.world.inventory.RemoteSlot;
import net.minecraft.world.inventory.Slot;
import net.minecraft.world.item.ItemStack;
import org.bukkit.Bukkit;
import org.bukkit.inventory.InventoryView;
import org.jspecify.annotations.Nullable;

/** Ties a menu a plugin runs with Minecraft's own menu classes to the window Rust shows. */
public final class MenuLink implements ContainerSynchronizer, MenuBacking {

    private static final byte[] NOTHING = new byte[0];
    private static final String MINECRAFT = "net.minecraft.";
    // Ticks until Rust has applied what Java sent.
    private static final int SETTLE = 1;

    private final AbstractContainerMenu menu;
    private final LivePlayer player;
    private final MenuViews.Linked view;
    private final int size;
    // True when the plugin works out the anvil result itself.
    private final boolean ownResult;
    // True when the plugin decides what happens to the items of a closed menu.
    private final boolean ownItems;
    // What each slot held when both sides last agreed.
    private final byte[][] local;
    private final byte[][] remote;
    private final int[] sentTick;
    private final List<Shown> shown = new ArrayList<>();
    private boolean open;
    private boolean preparing;
    private boolean resend;

    private MenuLink(AbstractContainerMenu menu, LivePlayer player, int code) {
        this.menu = menu;
        this.player = player;
        this.size = MenuViews.sizeOf(code);
        this.ownResult = menu instanceof AnvilMenu && overrides(menu, "createResult");
        this.ownItems = overrides(menu, "removed", Player.class)
                || overrides(menu, "clearContainer", Player.class, Container.class);
        this.local = new byte[size][];
        this.remote = new byte[size][];
        this.sentTick = new int[size];
        Arrays.fill(local, NOTHING);
        Arrays.fill(remote, NOTHING);
        Arrays.fill(sentTick, Integer.MIN_VALUE / 2);
        Component title = MenuMembers.title(menu);
        this.view = MenuViews.run(player(), code, title == null ? net.kyori.adventure.text.Component.empty()
                : PaperAdventure.asAdventure(title), this);
    }

    /** Returns the Bukkit view of a menu. */
    public static InventoryView view(AbstractContainerMenu menu) {
        InventoryView known = MenuMembers.view(menu);
        if (known != null) {
            return known;
        }
        if (menu instanceof Players.Shown shown) {
            return shown.view();
        }
        LivePlayer player = owner(menu);
        if (player == null) {
            throw new IllegalStateException("A menu needs the inventory of an online player to have a view");
        }
        InventoryView made = menu instanceof InventoryMenu ? ((MagnetitePlayer) player.getBukkitEntity()).inventoryView()
                : link(menu, player).view;
        MenuMembers.view(menu, made);
        return made;
    }

    private static MenuLink link(AbstractContainerMenu menu, LivePlayer player) {
        String name = Objects.requireNonNull(BuiltInRegistries.MENU.getKey(menu.getType())).getPath();
        int code = MenuViews.codeOf(name);
        if (code == 0) {
            throw new IllegalArgumentException("Menus of type " + name + " cannot be opened");
        }
        return new MenuLink(menu, player, code);
    }

    private static @Nullable LivePlayer owner(AbstractContainerMenu menu) {
        for (Slot slot : menu.slots) {
            if (slot.container instanceof Inventory inventory && inventory.player instanceof LivePlayer live) {
                return live;
            }
        }
        return null;
    }

    /** Opens a menu for its player. */
    static void show(AbstractContainerMenu menu) {
        if (view(menu) instanceof MenuViews.Linked linked && linked.backing() instanceof MenuLink link) {
            link.shown.clear();
            menu.setSynchronizer(link);
        }
    }

    // True when a class of the plugin replaces a method of a menu.
    private static boolean overrides(AbstractContainerMenu menu, String name, Class<?>... parameters) {
        for (Class<?> type = menu.getClass(); !type.getName().startsWith(MINECRAFT); type = type.getSuperclass()) {
            try {
                type.getDeclaredMethod(name, parameters);
                return true;
            } catch (NoSuchMethodException e) {
                // The parent may have it.
            }
        }
        return false;
    }

    private MagnetitePlayer player() {
        return (MagnetitePlayer) player.getBukkitEntity();
    }

    private void together(Runnable work) {
        if (player.getInventory() instanceof LiveInventory inventory) {
            inventory.hold(work);
        } else {
            work.run();
        }
    }

    private boolean settling(int slot) {
        return Bukkit.getCurrentTick() - sentTick[slot] <= SETTLE;
    }

    // Slots

    @Override
    public synchronized byte[][] read() {
        if (open) {
            byte[][] now = view.window();
            if (now != null) {
                receive(now);
            }
        }
        byte[][] out = new byte[size][];
        for (int i = 0; i < size; i++) {
            out[i] = Items.bytes(menu.getSlot(i).getItem());
        }
        return out;
    }

    @Override
    public synchronized void write(int slot, byte[] item) {
        together(() -> menu.getSlot(slot).set(Items.toMinecraft(item)));
    }

    // Takes what players changed in the window.
    private void receive(byte[][] slots) {
        together(() -> {
            for (int i = 0; i < size && i < slots.length; i++) {
                boolean result = ownResult && i == AnvilMenu.RESULT_SLOT;
                if (result || Arrays.equals(slots[i], remote[i]) || settling(i)) {
                    continue;
                }
                // A change the plugin made and that is still to be sent wins.
                if (Arrays.equals(Items.bytes(menu.getSlot(i).getItem()), local[i])) {
                    take(i, slots[i]);
                }
            }
        });
    }

    private void take(int slot, byte[] item) {
        ItemStack stack = Items.toMinecraft(item);
        remote[slot] = item;
        local[slot] = Items.bytes(stack);
        shown.get(slot + 1).force(stack);
        menu.getSlot(slot).set(stack);
    }

    // Window

    @Override
    public synchronized void open() {
        if (open) {
            return;
        }
        open = true;
        byte[][] slots = new byte[size][];
        for (int i = 0; i < size; i++) {
            slots[i] = Items.bytes(menu.getSlot(i).getItem());
            local[i] = slots[i];
            remote[i] = slots[i];
            sentTick[i] = Bukkit.getCurrentTick();
        }
        Component title = MenuMembers.title(menu);
        view.openRun(menu.containerId, title == null ? "" : Components.write(title), ownItems, slots);
        if (ownResult) {
            view.setSlot(AnvilMenu.RESULT_SLOT, slots[AnvilMenu.RESULT_SLOT]);
        }
    }

    @Override
    public boolean ownsResult() {
        return ownResult;
    }

    @Override
    public synchronized @Nullable Result prepare(byte[][] slots, @Nullable String rename) {
        if (!ownResult) {
            return null;
        }
        AnvilMenu anvil = (AnvilMenu) menu;
        preparing = true;
        resend = false;
        try {
            together(() -> {
                receive(slots);
                Slot result = anvil.getSlot(AnvilMenu.RESULT_SLOT);
                if (!anvil.getSlot(AnvilMenu.INPUT_SLOT).hasItem() && !anvil.getSlot(AnvilMenu.ADDITIONAL_SLOT).hasItem()) {
                    result.set(ItemStack.EMPTY);
                }
                anvil.setItemName(rename == null ? "" : rename);
                anvil.broadcastChanges();
            });
        } finally {
            preparing = false;
        }
        byte[] result = Items.bytes(anvil.getSlot(AnvilMenu.RESULT_SLOT).getItem());
        local[AnvilMenu.RESULT_SLOT] = result;
        remote[AnvilMenu.RESULT_SLOT] = result;
        return new Result(result, anvil.getCost(), resend);
    }

    @Override
    public synchronized void tick() {
        if (open) {
            together(menu::broadcastChanges);
        }
    }

    @Override
    public synchronized void closed() {
        if (!open) {
            return;
        }
        open = false;
        try {
            if (ownItems) {
                menu.removed(player);
            }
            PluginMembers.transferTo(menu, player.inventoryMenu, player.getBukkitEntity());
        } catch (RuntimeException | LinkageError e) {
            Logger.getLogger("Minecraft").log(Level.WARNING, "A plugin menu failed to close", e);
        } finally {
            if (player.containerMenu == menu) {
                player.containerMenu = player.inventoryMenu;
            }
        }
    }

    // What the menu wants to show

    @Override
    public synchronized void sendInitialData(AbstractContainerMenu menu, List<ItemStack> items, ItemStack carried, int[] data) {
        if (!open) {
            open();
        } else {
            for (int i = 0; i < size; i++) {
                sendSlotChange(menu, i, items.get(i));
            }
            if (preparing) {
                resend = true;
            } else {
                view.resend();
            }
        }
        for (int i = 0; i < data.length; i++) {
            sendDataChange(menu, i, data[i]);
        }
    }

    @Override
    public synchronized void sendSlotChange(AbstractContainerMenu menu, int slot, ItemStack stack) {
        if (slot >= size) {
            return;
        }
        byte[] item = Items.bytes(stack);
        if (Arrays.equals(item, local[slot])) {
            return;
        }
        local[slot] = item;
        remote[slot] = item;
        // The answer to the prepare event carries the result.
        if (!preparing || slot != AnvilMenu.RESULT_SLOT) {
            sentTick[slot] = Bukkit.getCurrentTick();
            view.setSlot(slot, item);
        }
    }

    @Override
    public synchronized void sendCarriedChange(AbstractContainerMenu menu, ItemStack stack) {
        player().setItemOnCursor(Items.toBukkit(Items.bytes(stack)));
    }

    @Override
    public synchronized void sendDataChange(AbstractContainerMenu menu, int id, int value) {
        if (!(menu instanceof AnvilMenu)) {
            view.setData(id, value);
        } else if (!preparing && view instanceof MenuViews.Anvil anvil) {
            anvil.setRepairCost(value);
        }
    }

    @Override
    public RemoteSlot createSlot() {
        Shown slot = new Shown();
        shown.add(slot);
        return slot;
    }

    /** What a slot last showed. */
    private static final class Shown implements RemoteSlot {

        private ItemStack stack = ItemStack.EMPTY;

        @Override
        public void force(ItemStack stack) {
            this.stack = stack.copy();
        }

        @Override
        public void receive(HashedStack stack) {
            // Rust checks what the client shows.
        }

        @Override
        public boolean matches(ItemStack stack) {
            return ItemStack.matches(this.stack, stack);
        }
    }
}
