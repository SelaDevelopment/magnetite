package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.event.player.PlayerAdvancementCriterionGrantEvent;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.MagnetiteInventoryView;
import dev.magnetite.bridge.inventory.MagnetiteMenuType;
import io.papermc.paper.event.inventory.TradeResultUpdateEvent;
import io.papermc.paper.event.player.PlayerAdvancementCriterionRevokeEvent;
import io.papermc.paper.event.player.PlayerAdvancementRevokeEvent;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicBoolean;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.TranslatableComponent;
import net.kyori.adventure.text.serializer.plain.PlainTextComponentSerializer;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Registry;
import org.bukkit.event.EventPriority;
import org.bukkit.event.HandlerList;
import org.bukkit.event.Listener;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.event.inventory.InventoryOpenEvent;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.inventory.AnvilInventory;
import org.bukkit.inventory.BlockInventoryHolder;
import org.bukkit.inventory.BrewerInventory;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.FurnaceInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.MenuType;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.MerchantInventory;
import org.bukkit.inventory.MerchantRecipe;
import org.bukkit.inventory.SmithingInventory;
import org.bukkit.inventory.SmithingTransformRecipe;
import org.bukkit.inventory.view.AnvilView;
import org.bukkit.inventory.view.BeaconView;
import org.bukkit.inventory.view.CrafterView;
import org.bukkit.inventory.view.EnchantmentView;
import org.bukkit.inventory.view.FurnaceView;
import org.bukkit.inventory.view.JukeboxView;
import org.bukkit.inventory.view.LecternView;
import org.bukkit.inventory.view.MerchantView;
import org.bukkit.inventory.view.builder.LocationInventoryViewBuilder;
import org.bukkit.inventory.view.builder.MerchantInventoryViewBuilder;
import org.bukkit.plugin.Plugin;
import org.bukkit.potion.PotionEffectType;

/** Menu type builders. */
@SuppressWarnings({"deprecation", "removal"})
final class MenuViewHarness {

    private static final int STEVE = 7;

    private final HookEventHarness.OnServer server;
    private final Plugin plugin;
    private final Listener owner = new Listener() { };
    private final MagnetitePlayer steve;

    private MenuViewHarness(HookEventHarness.OnServer server, Plugin plugin, MagnetitePlayer steve) {
        this.server = server;
        this.plugin = plugin;
        this.steve = steve;
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
        assertNotNull(plugin);
        MagnetitePlayer steve = (MagnetitePlayer) Bukkit.getPlayerExact("Steve");
        assertNotNull(steve);
        Field current = NativeTable.class.getDeclaredField("current");
        current.setAccessible(true);
        Object previous = current.get(null);
        current.set(null, withHostCall((NativeTable) previous));
        MenuViewHarness h = new MenuViewHarness(server, plugin, steve);
        try {
            h.registryAndBuilders();
            h.detachedFurnace();
            h.anvilStation();
            h.slotsOfMenus();
            h.titles();
            h.stationMethods();
            h.madeInventories();
            h.merchantAndTradeResult();
            h.validatorCloses();
            h.menuOverMenu();
            h.pluginClose();
            h.worldMenuOpens();
            h.advancementRevoke();
            h.advancementGrant();
        } finally {
            current.set(null, previous);
            FakeRust.MENU_VIEWS.clear();
            FakeRust.CONTAINERS.remove(STEVE + ":2");
            server.run(() -> {
                HandlerList.unregisterAll(h.owner);
                return null;
            });
        }
    }

    // The harness table with the host call and player menu stubs added.
    static NativeTable withHostCall(NativeTable table) throws Exception {
        Field downcalls = NativeTable.class.getDeclaredField("downcalls");
        downcalls.setAccessible(true);
        MethodHandle[] calls = ((MethodHandle[]) downcalls.get(table)).clone();
        calls[NativeTable.Slot.HOST_CALL.index()] = MethodHandles.lookup().findStatic(FakeRust.class, "hostCall",
                MethodType.methodType(int.class, int.class, int.class, MemorySegment.class, int.class,
                        MemorySegment.class, int.class));
        calls[NativeTable.Slot.PLAYER_MENU.index()] = MethodHandles.lookup().findStatic(FakeRust.class, "playerMenu",
                MethodType.methodType(int.class, int.class, int.class, MemorySegment.class, int.class));
        Object[] values = new Object[4];
        String[] names = {"table", "version", "downcalls", "eventFlags"};
        for (int i = 0; i < names.length; i++) {
            Field f = NativeTable.class.getDeclaredField(names[i]);
            f.setAccessible(true);
            values[i] = f.get(table);
        }
        values[2] = calls;
        for (Constructor<?> c : NativeTable.class.getDeclaredConstructors()) {
            if (c.getParameterCount() == 4) {
                c.setAccessible(true);
                return (NativeTable) c.newInstance(values);
            }
        }
        throw new IllegalStateException("no table constructor");
    }

    private static byte[] state(int window, int token, int code, int[] data, int[] ints, String... strs) {
        Wire.Writer w = new Wire.Writer().i32(window).i32(token).i32(code).text("").i32(0).i32(0);
        w.i32(data.length);
        for (int v : data) {
            w.i32(v);
        }
        w.i32(ints.length);
        for (int v : ints) {
            w.i32(v);
        }
        w.i32(strs.length);
        for (String s : strs) {
            w.text(s);
        }
        return w.toBytes();
    }

    // Ops Steve sent since a mark.
    private static List<Object[]> opsSince(int mark) {
        List<Object[]> out = new ArrayList<>();
        List<Object[]> all = FakeRust.MENU_OPS;
        for (int i = mark; i < all.size(); i++) {
            if ((Integer) all.get(i)[0] == STEVE) {
                out.add(new Object[] {all.get(i)[1], new Wire.Reader((byte[]) all.get(i)[2])});
            }
        }
        return out;
    }

    private static int op(Object[] entry) {
        return (Integer) entry[0];
    }

    private static Wire.Reader body(Object[] entry) {
        return (Wire.Reader) entry[1];
    }

    private static String plain(Component c) {
        return PlainTextComponentSerializer.plainText().serialize(c);
    }

    private void registryAndBuilders() throws Exception {
        server.run(() -> {
            int types = 0;
            for (Field f : MenuType.class.getFields()) {
                if (Modifier.isStatic(f.getModifiers()) && MenuType.class.isAssignableFrom(f.getType())) {
                    MenuType type = (MenuType) f.get(null);
                    MagnetiteMenuType made = assertInstanceOf(MagnetiteMenuType.class, type, f.getName());
                    assertTrue(made.code() != 0, f.getName());
                    assertSame(type, Registry.MENU.get(type.getKey()), f.getName());
                    types++;
                }
            }
            assertTrue(types >= 25, "every menu type of the API has an entry " + types);
            assertFalse(MenuType.GENERIC_9X1.builder() instanceof LocationInventoryViewBuilder);
            assertInstanceOf(LocationInventoryViewBuilder.class, MenuType.GENERIC_9X3.builder());
            assertInstanceOf(LocationInventoryViewBuilder.class, MenuType.GENERIC_9X6.builder());
            assertInstanceOf(LocationInventoryViewBuilder.class, MenuType.ANVIL.builder());
            assertInstanceOf(LocationInventoryViewBuilder.class, MenuType.JUKEBOX.builder());
            assertInstanceOf(MerchantInventoryViewBuilder.class, MenuType.MERCHANT.builder());
            assertEquals(AnvilView.class, MenuType.ANVIL.typed().getInventoryViewClass());
            assertEquals(JukeboxView.class, MenuType.JUKEBOX.getInventoryViewClass());
            assertEquals(InventoryView.class, MenuType.GENERIC_9X2.getInventoryViewClass());
            assertSame(MenuType.ANVIL, MenuType.ANVIL.typed(AnvilView.class));
            assertThrows(IllegalArgumentException.class, () -> MenuType.ANVIL.typed(FurnaceView.class));
            assertEquals(125, ((MagnetiteMenuType) (Object) MenuType.JUKEBOX).code());
            JukeboxView jukebox = MenuType.JUKEBOX.create(steve, Component.text("Discs"));
            assertEquals(InventoryType.CHEST, jukebox.getTopInventory().getType());
            assertEquals("Discs", plain(jukebox.title()));
            InventoryView chest = MenuType.GENERIC_9X2.create(steve, (Component) null);
            assertEquals(18, chest.getTopInventory().getSize());
            assertEquals("container.chest", ((TranslatableComponent) chest.title()).key());
            return null;
        });
    }

    private void detachedFurnace() throws Exception {
        int mark = FakeRust.MENU_OPS.size();
        FurnaceView furnace = (FurnaceView) server.run(() -> {
            FurnaceView view = MenuType.FURNACE.builder().title(Component.text("Oven")).build(steve);
            FurnaceInventory top = view.getTopInventory();
            top.setFuel(new ItemStack(Material.STONE));
            assertEquals(Material.STONE, top.getItem(1).getType());
            assertEquals(Material.STONE, top.getFuel().getType());
            assertEquals(InventoryType.FURNACE, top.getType());
            assertSame(MenuType.FURNACE, view.getMenuType());
            view.setBurnTime(50, 100);
            assertTrue(view.isBurning());
            assertEquals(0.5f, view.getBurnTime());
            steve.openInventory(view);
            return view;
        });
        List<Object[]> ops = opsSince(mark);
        assertEquals(10, op(ops.get(0)), "the token goes first");
        assertEquals(furnace instanceof MagnetiteInventoryView v ? v.token() : -1,
                body(ops.get(0)).i32());
        assertEquals(0, op(ops.get(1)), "a detached furnace opens as a plugin menu");
        Wire.Reader open = body(ops.get(1));
        assertEquals(0, open.i64(), "nothing is shared here");
        assertEquals(110, open.i32());
        assertTrue(open.text().contains("Oven"));
        assertEquals(3, open.i32());
        open.bytes();
        assertNotNull(ItemCodec.decode(open.bytes()), "the fuel goes with the menu");
        int token = ((MagnetiteInventoryView) furnace).token();
        assertEquals(8, op(ops.get(2)), "fields set before the open follow it");
        Wire.Reader field = body(ops.get(2));
        assertEquals(-token, field.i32());
        assertEquals(7, field.i32());
        assertEquals(0, field.i32());
        assertEquals(50, field.i32());
        FakeRust.MENU_VIEWS.put(STEVE, state(5, token, 110, new int[] {20, 200, 50, 100}, new int[0]));
        server.run(() -> {
            assertSame(furnace, steve.getOpenInventory(), "the token binds the built view to the open window");
            assertEquals(0.5f, furnace.getCookTime());
            assertEquals(0.1f, furnace.getBurnTime());
            return null;
        });
    }

    private void anvilStation() throws Exception {
        Location at = new Location(Bukkit.getWorlds().getFirst(), 1, 64, 1);
        FakeRust.MENU_VIEWS.remove(STEVE);
        int mark = FakeRust.MENU_OPS.size();
        AnvilView anvil = (AnvilView) server.run(() -> {
            AnvilView view = MenuType.ANVIL.builder().location(at).checkReachable(true).build(steve);
            view.setRepairCost(7);
            view.setMaximumRepairCost(50);
            assertEquals(7, view.getRepairCost());
            assertEquals(50, view.getMaximumRepairCost());
            assertEquals(0, FakeRust.MENU_OPS.size() - mark, "nothing is sent before the open");
            steve.openInventory(view);
            assertSame(view, steve.getOpenInventory(), "a queued open shows at once");
            return view;
        });
        int token = ((MagnetiteInventoryView) anvil).token();
        List<Object[]> ops = opsSince(mark);
        assertEquals(10, op(ops.get(0)));
        assertEquals(3, op(ops.get(1)), "an anvil opens as a station at its place");
        Wire.Reader station = body(ops.get(1));
        assertEquals(201, station.i32());
        station.text();
        assertEquals(1, station.i32());
        assertEquals(64, station.i32());
        assertEquals(1, station.i32());
        assertEquals(1, station.i32(), "reach is checked");
        Wire.Reader cost = body(ops.get(2));
        assertEquals(-token, cost.i32());
        assertEquals(2, cost.i32());
        assertEquals(7, cost.i32());
        Wire.Reader max = body(ops.get(3));
        assertEquals(-token, max.i32());
        assertEquals(3, max.i32());
        assertEquals(50, max.i32());

        FakeRust.CONTAINERS.put(STEVE + ":2", new byte[][] {ItemCodec.encode(new ItemStack(Material.STONE)), new byte[0],
                new byte[0]});
        FakeRust.MENU_VIEWS.put(STEVE, state(6, token, 114, new int[0], new int[] {1, 2, 9, 50, 0}, "Named"));
        int after = FakeRust.MENU_OPS.size();
        server.run(() -> {
            assertSame(anvil, steve.getOpenInventory());
            assertEquals("Named", anvil.getRenameText());
            assertEquals(2, anvil.getRepairItemCountCost());
            assertEquals(9, anvil.getRepairCost());
            assertEquals(50, anvil.getMaximumRepairCost());
            assertFalse(anvil.bypassesEnchantmentLevelRestriction());
            AnvilInventory top = anvil.getTopInventory();
            assertEquals(9, top.getRepairCost(), "the old inventory getters read the view");
            assertEquals("Named", top.getRenameText());
            assertEquals(Material.STONE, top.getItem(0).getType(), "slots come from the open menu");
            top.setItem(1, new ItemStack(Material.GOLD_BLOCK));
            anvil.bypassEnchantmentLevelRestriction(true);
            return null;
        });
        List<Object[]> writes = opsSince(after);
        assertEquals(List.of(7, 8), writes.stream().map(MenuViewHarness::op).toList(), "one slot and one field write");
        Wire.Reader slot = body(writes.get(0));
        assertEquals(6, slot.i32(), "a slot write goes to the open window");
        assertEquals(1, slot.i32());
        assertEquals(Material.GOLD_BLOCK, ItemCodec.decode(slot.bytes()).getType());
        Wire.Reader bypass = body(writes.get(1));
        assertEquals(6, bypass.i32());
        assertEquals(4, bypass.i32());
        assertEquals(1, bypass.i32());
    }

    private void slotsOfMenus() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        Location at = new Location(Bukkit.getWorlds().getFirst(), 1, 64, 1);
        server.run(() -> {
            InventoryView chest = MenuType.GENERIC_9X2.create(steve, (Component) null);
            assertTrue(chest.getItem(0).isEmpty(), "an empty slot of a view is air");
            assertNull(chest.getTopInventory().getItem(0), "and nothing in the inventory");
            assertNull(chest.getItem(InventoryView.OUTSIDE));
            assertThrows(IndexOutOfBoundsException.class, () -> chest.getItem(54));
            AnvilView anvil = MenuType.ANVIL.builder().location(at).build(steve);
            Inventory top = anvil.getTopInventory();
            assertEquals(3, top.getSize());
            assertEquals(2, top.getContents().length, "the result is not part of the contents");
            assertNull(top.getItem(9));
            assertEquals(at, top.getLocation());
            BlockInventoryHolder holder = assertInstanceOf(BlockInventoryHolder.class, top.getHolder());
            assertEquals(at.getBlock(), holder.getBlock());
            InventoryView table = MenuType.CRAFTING.builder().location(at).build(steve);
            assertSame(steve, table.getTopInventory().getHolder());
            assertTrue(table.getTopInventory().getContents()[0].isEmpty());
            CrafterView crafter = MenuType.CRAFTER_3X3.builder().location(at).build(steve);
            assertEquals(10, crafter.getTopInventory().getSize(), "nine inputs and one result");
            assertSame(crafter.getTopInventory(), crafter.getInventory(8));
            assertSame(crafter.getTopInventory(), crafter.getInventory(45));
            assertSame(crafter.getBottomInventory(), crafter.getInventory(9));
            BeaconView beacon = MenuType.BEACON.builder().location(at).build(steve);
            assertEquals(1, beacon.getTopInventory().getMaxStackSize());
            beacon.setPrimaryEffect(PotionEffectType.POISON);
            assertNull(beacon.getPrimaryEffect(), "beacons never give poison");
            beacon.setPrimaryEffect(PotionEffectType.SPEED);
            assertEquals(PotionEffectType.SPEED, beacon.getPrimaryEffect());
            LecternView lectern = MenuType.LECTERN.builder().location(at).build(steve);
            lectern.setPage(4);
            assertEquals(0, lectern.getPage(), "a lectern without a book has one page");
            smithing(MenuType.SMITHING.builder().location(at).build(steve).getTopInventory());
            assertEquals(List.of(steve), steve.inventoryView().getTopInventory().getViewers());
            return null;
        });
    }

    private void titles() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        int mark = FakeRust.MENU_OPS.size();
        int token = server.run(() -> {
            InventoryView view = MenuType.GENERIC_9X1.create(steve, Component.text("One"));
            view.setTitle("Early");
            assertEquals(mark, FakeRust.MENU_OPS.size(), "a closed view tells nobody");
            steve.openInventory(view);
            view.setTitle("§cLate");
            assertEquals("§cLate", view.getTitle());
            assertEquals("One", view.getOriginalTitle());
            assertThrows(IllegalArgumentException.class, () -> view.setTitle(null));
            assertThrows(IllegalArgumentException.class, () -> steve.inventoryView().setTitle("Mine"));
            return ((MagnetiteInventoryView) view).token();
        }) instanceof Integer i ? i : 0;
        List<Object[]> ops = opsSince(mark);
        Object[] last = ops.getLast();
        assertEquals(15, op(last));
        Wire.Reader body = body(last);
        assertEquals(-token, body.i32());
        assertTrue(body.text().contains("Late"));
    }

    private void stationMethods() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        Location at = new Location(Bukkit.getWorlds().getFirst(), 3, 64, 3);
        int mark = FakeRust.MENU_OPS.size();
        server.run(() -> {
            assertNull(steve.openWorkbench(at, false), "no crafting table stands there");
            InventoryView table = steve.openWorkbench(at, true);
            assertNotNull(table);
            assertSame(table, steve.getOpenInventory());
            assertEquals(InventoryType.WORKBENCH, table.getType());
            assertInstanceOf(AnvilView.class, steve.openAnvil(at, true));
            return null;
        });
        List<Object[]> stations = opsSince(mark).stream().filter(o -> op(o) == 3).toList();
        assertEquals(2, stations.size());
        Wire.Reader first = body(stations.getFirst());
        assertEquals(200, first.i32());
        first.text();
        assertEquals(3, first.i32());
        assertEquals(64, first.i32());
        assertEquals(3, first.i32());
        assertEquals(0, first.i32(), "a forced menu checks no reach");
    }

    private static void smithing(Inventory made) {
        Wire.Writer list = new Wire.Writer().i32(1).text("magnetite_test:gilded").i32(4)
                .bytes(new byte[] {1, 4, 0, 0}).text("").text("");
        FakeRust.recipes = list.i32(1).i32(1).i32(1).i32(1).i32(1).i32(1).i32(1).toBytes();
        try {
            SmithingInventory table = assertInstanceOf(SmithingInventory.class, made);
            for (int slot = 0; slot < 3; slot++) {
                table.setItem(slot, new ItemStack(Material.STONE));
            }
            assertNull(table.getRecipe(), "no result yet");
            table.setResult(new ItemStack(Material.GOLD_BLOCK));
            assertInstanceOf(SmithingTransformRecipe.class, table.getRecipe());
            table.setItem(2, null);
            assertNull(table.getRecipe());
        } finally {
            FakeRust.recipes = new Wire.Writer().i32(0).toBytes();
        }
    }

    private void madeInventories() throws Exception {
        server.run(() -> {
            CraftingInventory grid = assertInstanceOf(CraftingInventory.class,
                    MenuType.CRAFTING.create(steve, Component.text("Grid")).getTopInventory());
            assertArrayEquals(new ItemStack[9], grid.getMatrix(), "empty cells are null");
            grid.setItem(5, new ItemStack(Material.STONE));
            assertEquals(Material.STONE, grid.getMatrix()[4].getType());
            Inventory crafter = MenuType.CRAFTER_3X3.create(steve, Component.text("Crafter")).getTopInventory();
            assertEquals(10, crafter.getSize());
            assertEquals(9, crafter.getContents().length, "the result isn't part of the contents");
            Inventory furnace = Bukkit.createInventory(null, InventoryType.FURNACE);
            assertInstanceOf(FurnaceInventory.class, furnace).setFuel(new ItemStack(Material.STONE));
            assertEquals(Material.STONE, furnace.getItem(1).getType());
            assertInstanceOf(BrewerInventory.class, Bukkit.createInventory(null, InventoryType.BREWING));
            assertThrows(IllegalArgumentException.class,
                    () -> Bukkit.createInventory(null, InventoryType.CRAFTING));
            assertEquals(1, Bukkit.createInventory(null, InventoryType.LECTERN).getMaxStackSize());
            Inventory chest = Bukkit.createInventory(null, 9);
            assertThrows(ArrayIndexOutOfBoundsException.class, () -> chest.getItem(9));
            assertNull(steve.getInventory().getItem(50));
            return null;
        });
    }

    private void merchantAndTradeResult() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        List<TradeResultUpdateEvent> heard = new CopyOnWriteArrayList<>();
        server.run(() -> {
            Bukkit.getPluginManager().registerEvent(TradeResultUpdateEvent.class, owner, EventPriority.NORMAL,
                    (l, e) -> heard.add((TradeResultUpdateEvent) e), plugin);
            return null;
        });
        int mark = FakeRust.MENU_OPS.size();
        Object[] made = (Object[]) server.run(() -> {
            Merchant merchant = Bukkit.createMerchant();
            MerchantRecipe recipe = new MerchantRecipe(new ItemStack(Material.GOLD_BLOCK), 5);
            recipe.addIngredient(new ItemStack(Material.STONE));
            merchant.setRecipes(List.of(recipe));
            MerchantView view = MenuType.MERCHANT.builder().merchant(merchant).title(Component.text("Shop")).build(steve);
            assertSame(merchant, view.getMerchant());
            steve.openInventory(view);
            return new Object[] {view, recipe};
        });
        MerchantView view = (MerchantView) made[0];
        List<Object[]> ops = opsSince(mark);
        assertEquals(10, op(ops.get(0)));
        assertEquals(4, op(ops.get(1)), "a merchant view opens through the merchant op");
        Wire.Reader record = body(ops.get(1));
        assertTrue(record.text().contains("Shop"));
        assertEquals(1, record.i32());
        assertEquals(0, record.i32());
        assertEquals(1, record.i32(), "the offers go with the open");
        int token = ((MagnetiteInventoryView) view).token();
        FakeRust.MENU_VIEWS.put(STEVE, state(8, token, 126, new int[0], new int[] {0, 1, 0}));
        byte[] result = ItemCodec.encode(new ItemStack(Material.GOLD_BLOCK));
        fire(141, new Wire.Writer().i32(STEVE).i32(8).i32(0).bytes(result));
        fire(141, new Wire.Writer().i32(STEVE).i32(8).i32(-1).bytes(new byte[0]));
        assertEquals(2, heard.size());
        assertSame(view, heard.get(0).getView(), "the event carries the open typed view");
        assertSame(made[1], heard.get(0).getRecipe());
        assertEquals(Material.GOLD_BLOCK, heard.get(0).getResult().getType());
        assertNull(heard.get(1).getRecipe(), "no active offer gives no recipe");
        assertNull(heard.get(1).getResult(), "an empty result is null like Paper");
        server.run(() -> {
            MerchantInventory top = view.getTopInventory();
            assertEquals(0, top.getSelectedRecipeIndex());
            assertSame(made[1], top.getSelectedRecipe());
            assertSame(view.getMerchant(), top.getMerchant());
            return null;
        });
    }

    private void validatorCloses() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        AtomicBoolean allowed = new AtomicBoolean(true);
        InventoryView view = (InventoryView) server.run(() -> {
            InventoryView v = MenuType.GENERIC_9X3.builder().validator(p -> allowed.get()).build(steve);
            steve.openInventory(v);
            return v;
        });
        int token = ((MagnetiteInventoryView) view).token();
        FakeRust.MENU_VIEWS.put(STEVE, state(9, token, 3, new int[0], new int[0]));
        int mark = FakeRust.MENU_OPS.size();
        server.run(() -> {
            assertSame(view, steve.getOpenInventory());
            steve.tickMenu();
            assertTrue(opsSince(mark).isEmpty(), "a passing validator keeps the menu");
            allowed.set(false);
            steve.tickMenu();
            return null;
        });
        List<Object[]> ops = opsSince(mark);
        assertEquals(1, ops.size());
        assertEquals(1, op(ops.get(0)), "a failing validator closes the menu");
    }

    // A close as Rust reports it.
    private static Wire.Writer closing(ItemStack first, int reason) {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(1).i32(1).i32(9).bytes(ItemCodec.encode(first));
        for (int i = 1; i < 9; i++) {
            w.bytes(new byte[0]);
        }
        return w.i32(reason);
    }

    private static Wire.Writer clicking(int slot, ItemStack first) {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(1).i32(1).i32(slot).i32(0).i32(0)
                .text("PICKUP_ALL").i32(0).text("").i32(9).bytes(ItemCodec.encode(first));
        for (int i = 1; i < 9; i++) {
            w.bytes(new byte[0]);
        }
        return w.bytes(new byte[0]).bytes(new byte[0]);
    }

    private static int lastToken(int mark) {
        int token = 0;
        for (Object[] entry : opsSince(mark)) {
            if (op(entry) == 10) {
                token = body(entry).i32();
            }
        }
        return token;
    }

    private void menuOverMenu() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        List<InventoryCloseEvent> closed = new CopyOnWriteArrayList<>();
        List<InventoryClickEvent> clicked = new CopyOnWriteArrayList<>();
        ItemStack stone = new ItemStack(Material.STONE);
        ItemStack gold = new ItemStack(Material.GOLD_BLOCK);
        int mark = FakeRust.MENU_OPS.size();
        Inventory[] menus = (Inventory[]) server.run(() -> {
            Bukkit.getPluginManager().registerEvent(InventoryCloseEvent.class, owner, EventPriority.NORMAL,
                    (l, e) -> closed.add((InventoryCloseEvent) e), plugin);
            Bukkit.getPluginManager().registerEvent(InventoryClickEvent.class, owner, EventPriority.NORMAL,
                    (l, e) -> clicked.add((InventoryClickEvent) e), plugin);
            Inventory first = Bukkit.createInventory(null, 9, Component.text("First"));
            first.setItem(0, stone);
            Inventory second = Bukkit.createInventory(null, 9, Component.text("Second"));
            second.setItem(0, gold);
            steve.openInventory(first);
            return new Inventory[] {first, second};
        });
        FakeRust.MENU_VIEWS.put(STEVE, state(11, lastToken(mark), 1, new int[0], new int[0]));
        server.run(() -> {
            assertSame(menus[0], steve.getOpenInventory().getTopInventory());
            steve.openInventory(menus[1]);
            assertSame(menus[1], steve.getOpenInventory().getTopInventory(), "the new menu shows at once");
            return null;
        });
        fire(22, clicking(0, stone));
        assertSame(menus[0], clicked.getLast().getInventory(), "a click before the change belongs to the old menu");
        fire(23, closing(stone, 2));
        assertEquals(1, closed.size());
        assertSame(menus[0], closed.getFirst().getInventory(), "the old menu closes, not the new one");
        assertEquals(InventoryCloseEvent.Reason.OPEN_NEW, closed.getFirst().getReason());
        FakeRust.MENU_VIEWS.put(STEVE, state(12, lastToken(mark), 1, new int[0], new int[0]));
        server.run(() -> {
            assertSame(menus[1], steve.getOpenInventory().getTopInventory(), "the new menu stays open");
            assertEquals(Material.GOLD_BLOCK, menus[1].getItem(0).getType(), "the new menu keeps its own items");
            assertEquals(List.of(steve), menus[1].getViewers());
            assertTrue(menus[0].getViewers().isEmpty());
            return null;
        });
        fire(22, clicking(0, gold));
        assertSame(menus[1], clicked.getLast().getInventory(), "clicks reach the new menu");
        fire(23, closing(gold, 1));
        assertSame(menus[1], closed.getLast().getInventory());
        assertEquals(InventoryCloseEvent.Reason.PLAYER, closed.getLast().getReason());
        FakeRust.MENU_VIEWS.remove(STEVE);
        server.run(() -> {
            assertEquals(InventoryType.CRAFTING, steve.getOpenInventory().getType());
            assertTrue(menus[1].getViewers().isEmpty());
            return null;
        });
    }

    private void pluginClose() throws Exception {
        List<InventoryCloseEvent> closed = new CopyOnWriteArrayList<>();
        int mark = FakeRust.MENU_OPS.size();
        Inventory menu = (Inventory) server.run(() -> {
            Bukkit.getPluginManager().registerEvent(InventoryCloseEvent.class, owner, EventPriority.NORMAL,
                    (l, e) -> closed.add((InventoryCloseEvent) e), plugin);
            Inventory made = Bukkit.createInventory(null, 9, Component.text("Menu"));
            steve.openInventory(made);
            return made;
        });
        FakeRust.MENU_VIEWS.put(STEVE, state(13, lastToken(mark), 1, new int[0], new int[0]));
        int before = FakeRust.MENU_OPS.size();
        server.run(() -> {
            assertSame(menu, steve.getOpenInventory().getTopInventory());
            steve.closeInventory();
            assertSame(steve.inventoryView(), steve.getOpenInventory(), "a closed menu is gone at once");
            return null;
        });
        List<Object[]> ops = opsSince(before);
        assertEquals(1, op(ops.getFirst()));
        fire(23, closing(new ItemStack(Material.STONE), body(ops.getFirst()).i32()));
        assertSame(menu, closed.getFirst().getInventory());
        assertEquals(InventoryCloseEvent.Reason.PLUGIN, closed.getFirst().getReason());
        FakeRust.MENU_VIEWS.remove(STEVE);
    }

    private void worldMenuOpens() throws Exception {
        FakeRust.MENU_VIEWS.remove(STEVE);
        List<InventoryView> opened = new CopyOnWriteArrayList<>();
        server.run(() -> {
            Bukkit.getPluginManager().registerEvent(InventoryOpenEvent.class, owner, EventPriority.NORMAL,
                    (l, e) -> opened.add(((InventoryOpenEvent) e).getView()), plugin);
            return null;
        });
        fire(24, new Wire.Writer().i32(STEVE).i32(115).text("").i32(2).bytes(new byte[0]).bytes(new byte[0]).i32(2)
                .i32(3).i32(64).i32(3));
        assertEquals(1, opened.size());
        EnchantmentView view = assertInstanceOf(EnchantmentView.class, opened.getFirst(),
                "a menu opened in the world shows as its typed view");
        FakeRust.MENU_VIEWS.put(STEVE, state(10, 0, 115, new int[0], new int[] {1234}));
        server.run(() -> {
            assertSame(view, steve.getOpenInventory(), "the open event view takes the window");
            assertEquals(1234, view.getEnchantmentSeed());
            return null;
        });
        FakeRust.MENU_VIEWS.remove(STEVE);
        server.run(() -> {
            InventoryView now = steve.getOpenInventory();
            assertFalse(now instanceof EnchantmentView, "a closed menu shows the inventory");
            assertSame(steve.inventoryView(), now);
            return null;
        });
    }

    private void advancementRevoke() throws Exception {
        List<String> heard = new CopyOnWriteArrayList<>();
        AtomicBoolean keep = new AtomicBoolean(true);
        server.run(() -> {
            Bukkit.getPluginManager().registerEvent(
                    PlayerAdvancementCriterionRevokeEvent.class, owner,
                    EventPriority.NORMAL, (l, e) -> {
                        var event = (PlayerAdvancementCriterionRevokeEvent) e;
                        heard.add("criterion " + event.getAdvancement().getKey() + " " + event.getCriterion());
                        event.setCancelled(keep.get());
                    }, plugin);
            Bukkit.getPluginManager().registerEvent(PlayerAdvancementRevokeEvent.class,
                    owner, EventPriority.NORMAL, (l, e) -> heard.add("advancement "
                            + ((PlayerAdvancementRevokeEvent) e).getAdvancement().getKey()),
                    plugin);
            return null;
        });
        Wire.Writer payload = new Wire.Writer().i32(STEVE).text("minecraft:story/root").text("crafting_table").i32(1);
        byte[] kept = fire(142, payload);
        assertEquals(List.of("criterion minecraft:story/root crafting_table"), heard);
        assertTrue(kept.length == 1 && kept[0] == 1, "a cancelled revoke keeps the criterion");
        keep.set(false);
        heard.clear();
        assertEquals(0, fire(142, new Wire.Writer().i32(STEVE).text("minecraft:story/root").text("crafting_table")
                .i32(1)).length, "a revoke that goes ahead answers nothing");
        assertEquals(List.of("criterion minecraft:story/root crafting_table", "advancement minecraft:story/root"), heard,
                "undoing the advancement fires the revoke event after the criterion one");
        heard.clear();
        fire(142, new Wire.Writer().i32(STEVE).text("minecraft:story/root").text("other").i32(0));
        assertEquals(List.of("criterion minecraft:story/root other"), heard, "a revoke that keeps it done fires one event");
    }

    private void advancementGrant() throws Exception {
        List<String> heard = new CopyOnWriteArrayList<>();
        AtomicBoolean stop = new AtomicBoolean(true);
        server.run(() -> {
            Bukkit.getPluginManager().registerEvent(
                    PlayerAdvancementCriterionGrantEvent.class, owner,
                    EventPriority.NORMAL, (l, e) -> {
                        var event = (PlayerAdvancementCriterionGrantEvent) e;
                        heard.add(event.getPlayer().getName() + " " + event.getAdvancement().getKey() + " "
                                + event.getCriterion());
                        event.setCancelled(stop.get());
                    }, plugin);
            return null;
        });
        Wire.Writer payload = new Wire.Writer().i32(STEVE).text("minecraft:story/root").text("crafting_table");
        byte[] refused = fire(143, payload);
        assertTrue(refused.length == 1 && refused[0] == 1, "a cancelled grant leaves the criterion undone");
        stop.set(false);
        byte[] granted = fire(143, payload);
        assertTrue(granted.length == 0 || granted[0] == 0, "a grant that goes ahead is not cancelled");
        String line = "Steve minecraft:story/root crafting_table";
        assertEquals(List.of(line, line), heard);
    }

    // Fires one event through the upcall body and returns the result bytes.
    private byte[] fire(int kind, Wire.Writer payload) throws Exception {
        byte[] bytes = payload.toBytes();
        try (Arena arena = Arena.ofShared()) {
            MemorySegment out = arena.allocate(256);
            MemorySegment in = arena.allocateFrom(JAVA_BYTE, bytes);
            int n = (Integer) server.run(() -> Upcalls.event(kind, in, bytes.length, out, 256));
            return n <= 0 ? new byte[0] : out.asSlice(0, n).toArray(JAVA_BYTE);
        }
    }
}
