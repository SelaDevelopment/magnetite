package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;

import com.destroystokyo.paper.event.block.AnvilDamagedEvent;
import com.destroystokyo.paper.event.block.BeaconEffectEvent;
import com.destroystokyo.paper.event.inventory.PrepareResultEvent;
import com.destroystokyo.paper.event.player.PlayerRecipeBookClickEvent;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.event.block.BeaconActivatedEvent;
import io.papermc.paper.event.block.BeaconDeactivatedEvent;
import io.papermc.paper.event.block.BlockLockCheckEvent;
import io.papermc.paper.event.block.DragonEggFormEvent;
import io.papermc.paper.event.block.VaultChangeStateEvent;
import io.papermc.paper.event.inventory.ItemCraftedEvent;
import io.papermc.paper.event.inventory.PlayerBundleItemSelectEvent;
import io.papermc.paper.event.player.PlayerChangeBeaconEffectEvent;
import io.papermc.paper.event.player.PlayerInventorySlotChangeEvent;
import io.papermc.paper.event.player.PlayerLecternPageChangeEvent;
import io.papermc.paper.event.player.PlayerOpenSignEvent;
import io.papermc.paper.event.player.PlayerSignCommandPreprocessEvent;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.sound.Sound;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Block;
import org.bukkit.entity.Player;
import org.bukkit.event.Event;
import org.bukkit.event.block.BlockCookEvent;
import org.bukkit.event.block.BlockExpEvent;
import org.bukkit.event.block.BlockReceiveGameEvent;
import org.bukkit.event.block.BrewingStartEvent;
import org.bukkit.event.block.VaultDisplayItemEvent;
import org.bukkit.event.entity.EntityPlaceEvent;
import org.bukkit.event.inventory.BrewingStandFuelEvent;
import org.bukkit.event.inventory.FurnaceBurnEvent;
import org.bukkit.event.inventory.FurnaceExtractEvent;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCreativeEvent;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.event.player.PlayerRecipeBookSettingsChangeEvent;
import org.bukkit.event.player.PlayerSignOpenEvent;
import org.bukkit.event.player.PlayerTakeLecternBookEvent;
import org.bukkit.inventory.CraftingInventory;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.plugin.Plugin;
import org.bukkit.potion.PotionEffect;
import org.bukkit.potion.PotionEffectType;

/** Payloads of the cooking and menu events as Rust builds them. */
@SuppressWarnings({"deprecation", "removal"})
final class MenuEventHarness extends BlockEventHarness {

    private static final int LECTERN = 62;
    private static final int SIGN = 64;
    private static final byte[] NOTHING = new byte[0];

    private MenuEventHarness(HookEventHarness.OnServer server, Plugin plugin) {
        super(server, plugin);
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        MenuEventHarness h = new MenuEventHarness(server, Bukkit.getPluginManager().getPlugin("AdapterBase"));
        try {
            h.cookingBlocks();
            h.stationResults();
            h.beaconsAndVaults();
            h.locksAndAnvils();
            h.lecternsAndSigns();
            h.recipeBooks();
            h.ownInventory();
            h.creativeAndBundles();
            h.slotsAndPlacedEntities();
        } finally {
            h.forget();
        }
    }

    // A menu of a player with no slots.
    private static Wire.Writer menu(int code) {
        return new Wire.Writer().i32(0).i32(STEVE).i32(code).i32(0);
    }

    private static void spot(Wire.Writer w) {
        w.i32(1).i32(2).i32(3);
    }

    private void put(int state) throws Exception {
        server.run(() -> {
            Block block = Bukkit.getWorlds().getFirst().getBlockAt(1, 2, 3);
            block.setBlockData(StateBlockData.ofState(state));
            return null;
        });
    }

    private void cookingBlocks() throws Exception {
        on(BlockCookEvent.class, e -> {
            seen.add("cook " + e.getSource().getType() + " " + e.getRecipe());
            e.setResult(new ItemStack(Material.GOLD_BLOCK, 5));
        });
        on(BrewingStartEvent.class, e -> {
            seen.add("brew " + e.getSource().getAmount() + " " + e.getBrewingTime());
            e.setBrewingTime(30);
            e.setRecipeBrewTime(60);
        });
        on(BrewingStandFuelEvent.class, e -> {
            seen.add("fuel " + e.getFuelPower());
            e.setConsuming(false);
            e.setFuelPower(7);
        });
        on(BlockExpEvent.class, e -> {
            String who = e instanceof FurnaceExtractEvent f
                    ? f.getPlayer().getName() + " " + f.getItemType() + " " + f.getItemAmount() : "nobody";
            seen.add("exp " + who + " " + e.getExpToDrop());
            e.setExpToDrop(9);
        });
        on(FurnaceBurnEvent.class, e -> {
            seen.add("burn " + e.getBurnTime());
            e.setBurning(false);
            e.setConsumeFuel(false);
        });
        assertEquals(5, amount(rest(fire(197, at(1, 2, 3).bytes(STONES).bytes(GOLD).text("")))));
        Wire.Reader brew = rest(fire(199, at(1, 2, 3).bytes(STONES).i32(400)));
        assertEquals(30, brew.i32());
        assertEquals(60, brew.i32());
        Wire.Reader fuel = rest(fire(201, at(1, 2, 3).bytes(STONES).i32(20)));
        assertEquals(7, fuel.i32());
        assertEquals(0, fuel.i32(), "the fuel stays");
        assertEquals(9, rest(fire(202, at(1, 2, 3).i32(4).i32(-1))).i32());
        assertEquals(9, rest(fire(202, at(1, 2, 3).i32(4).i32(STEVE).bytes(STONES))).i32());
        Wire.Reader burn = rest(fire(54, at(1, 2, 3).bytes(STONES).i32(1600)));
        assertEquals(1600, burn.i32());
        assertEquals(0, burn.i32());
        assertEquals(0, burn.i32());
        expect("cook STONE null", "brew 3 400", "fuel 20", "exp nobody 4", "exp Steve STONE 3 4", "burn 1600");
    }

    private void stationResults() throws Exception {
        on(PrepareResultEvent.class, e -> {
            Inventory top = e.getInventory();
            seen.add(top.getType() + " " + top.getSize() + " " + top.getItem(0).getAmount() + " " + e.getResult());
            e.setResult(new ItemStack(Material.GOLD_BLOCK, 5));
        });
        int[][] stations = {{120, 3}, {119, 4}, {122, 2}};
        for (int[] station : stations) {
            int slots = station[1];
            Wire.Writer w = new Wire.Writer().i32(STEVE).i32(station[0]).i32(slots).bytes(STONES);
            for (int i = 1; i < slots; i++) {
                w.i32(0);
            }
            byte[] answer = fire(87, w.text(""));
            assertEquals(2, answer[0]);
            assertEquals(5, amount(rest(answer)));
        }
        expect("CARTOGRAPHY 3 3 null", "LOOM 4 3 null", "STONECUTTER 2 3 null");
    }

    private void beaconsAndVaults() throws Exception {
        on(BeaconActivatedEvent.class, e -> seen.add("on " + spot(e.getBlock())));
        on(BeaconDeactivatedEvent.class, e -> seen.add("off " + spot(e.getBlock())));
        on(BeaconEffectEvent.class, e -> {
            PotionEffect now = e.getEffect();
            seen.add(now.getType().getKey().getKey() + " " + now.getDuration() + " " + e.isPrimary());
            e.setEffect(new PotionEffect(PotionEffectType.HASTE, 40, 2, false, false, true));
        });
        on(DragonEggFormEvent.class, e -> {
            seen.add("egg " + e.isCancelled() + " " + e.getNewState().getType());
            e.setCancelled(false);
        });
        on(BlockReceiveGameEvent.class, e -> {
            seen.add("heard " + e.getEvent().getKey().getKey() + " " + e.isCancelled());
            e.setCancelled(!e.isCancelled());
        });
        on(VaultChangeStateEvent.class, e -> {
            seen.add("vault " + e.getCurrentState() + " " + e.getNewState() + " " + e.getPlayer().getName());
            e.setCancelled(true);
        });
        on(VaultDisplayItemEvent.class, e -> {
            seen.add("shows " + e.getDisplayItem().getAmount());
            e.setDisplayItem(new ItemStack(Material.GOLD_BLOCK, 2));
        });
        fire(203, at(1, 2, 3).i32(1));
        fire(203, at(1, 2, 3).i32(0));
        Wire.Reader effect = rest(fire(204, at(1, 2, 3).i32(STEVE).i32(1).text("minecraft:speed").i32(220).i32(0)
                .i32(1).i32(1).i32(1)));
        assertEquals("minecraft:haste", effect.text());
        assertEquals(40, effect.i32());
        assertEquals(2, effect.i32());
        assertEquals(0, effect.i32());
        assertEquals(0, effect.i32());
        assertEquals(1, effect.i32());
        assertEquals(0, fire(205, at(1, 2, 3).i32(STONE).i32(1))[0], "a plugin wants a second egg");
        assertEquals(1, fire(206, at(1, 2, 3).text("minecraft:step").i32(STEVE).i32(1))[0]);
        assertEquals(0, fire(206, at(1, 2, 3).text("minecraft:step").i32(-1).i32(0))[0]);
        assertEquals(1, fire(207, at(1, 2, 3).i32(STEVE).text("inactive").text("active"))[0]);
        assertEquals(2, amount(rest(fire(208, at(1, 2, 3).bytes(STONES)))));
        expect("on 1 2 3", "off 1 2 3", "speed 220 true", "egg true STONE", "heard step false", "heard step true",
                "vault INACTIVE ACTIVE Steve", "shows 3");
    }

    private void locksAndAnvils() throws Exception {
        on(BlockLockCheckEvent.class, e -> {
            seen.add("lock " + e.getResult() + " " + e.getLockedSound().name().value());
            e.setKeyItem(new ItemStack(Material.STONE, 4));
            e.denyWithMessageAndSound(Component.text("No"), Sound.sound(Key.key("a:b"), Sound.Source.BLOCK, 2f, 3f));
        });
        on(AnvilDamagedEvent.class, e -> {
            seen.add("anvil " + e.getDamageState() + " " + e.getInventory().getSize());
            e.setDamageState(AnvilDamagedEvent.DamageState.FULL);
        });
        Wire.Writer lock = new Wire.Writer().i32(0).i32(STEVE);
        spot(lock);
        Wire.Reader says = rest(fire(209, lock.text("{\"text\":\"Locked\"}")));
        assertEquals(2, says.i32());
        assertEquals(1, says.i32());
        assertEquals(4, amount(says));
        assertEquals("\"No\"", says.text());
        assertEquals("a:b", says.text());
        assertEquals(2, Double.longBitsToDouble(says.i64()));
        assertEquals(3, Double.longBitsToDouble(says.i64()));
        Wire.Writer anvil = menu(114);
        spot(anvil);
        assertEquals(0, rest(fire(210, anvil.i32(3))).i32());
        expect("lock DEFAULT block.chest.locked", "anvil BROKEN 3");
    }

    private void lecternsAndSigns() throws Exception {
        on(PlayerLecternPageChangeEvent.class, e -> {
            seen.add("page " + e.getOldPage() + " " + e.getNewPage() + " " + e.getPageChangeDirection() + " "
                    + spot(e.getLectern().getBlock()) + " " + e.getBook().getAmount());
            e.setNewPage(6);
        });
        on(PlayerTakeLecternBookEvent.class, e -> {
            seen.add("take " + e.getPlayer().getName());
            e.setCancelled(true);
        });
        on(PlayerOpenSignEvent.class, e -> seen.add("sign " + e.getSide() + " " + e.getCause()));
        on(PlayerSignOpenEvent.class, e -> {
            seen.add("then " + e.getSide() + " " + e.getCause());
            e.setCancelled(true);
        });
        on(PlayerSignCommandPreprocessEvent.class, e -> {
            seen.add("runs " + e.getMessage() + " " + spot(e.getSign().getBlock()));
            e.setMessage("/other");
        });
        put(LECTERN);
        Wire.Writer page = new Wire.Writer().i32(0).i32(STEVE).i32(123).i32(1).bytes(STONES);
        spot(page);
        assertEquals(6, rest(fire(211, page.i32(3).i32(2))).i32());
        Wire.Writer take = menu(123);
        spot(take);
        assertEquals(1, fire(212, take)[0]);
        put(SIGN);
        Wire.Writer open = new Wire.Writer().i32(0).i32(STEVE);
        spot(open);
        assertEquals(1, fire(213, open.i32(0).text("PLACE"))[0]);
        Wire.Writer command = new Wire.Writer().i32(0).i32(STEVE);
        spot(command);
        assertEquals("/other", rest(fire(214, command.i32(1).text("/say hi"))).text());
        put(STONE);
        expect("page 3 2 LEFT 1 2 3 3", "take Steve", "sign BACK PLACE", "then BACK PLACE", "runs /say hi 1 2 3");
    }

    private void recipeBooks() throws Exception {
        on(PlayerRecipeBookClickEvent.class, e -> {
            seen.add("recipe " + e.getRecipe() + " " + e.isMakeAll());
            e.setRecipe(new NamespacedKey("a", "b"));
            e.setMakeAll(false);
        });
        on(PlayerRecipeBookSettingsChangeEvent.class,
                e -> seen.add("book " + e.getRecipeBookType() + " " + e.isOpen() + " " + e.isFiltering()));
        on(ItemCraftedEvent.class, e -> seen.add("made " + e.getCraftedItem().getAmount()));
        Wire.Reader click = rest(fire(215, new Wire.Writer().i32(0).i32(STEVE).text("minecraft:stick").i32(1)));
        assertEquals("a:b", click.text());
        assertEquals(0, click.i32());
        fire(216, new Wire.Writer().i32(0).i32(STEVE).i32(2).i32(1).i32(0));
        fire(220, new Wire.Writer().i32(0).i32(STEVE).bytes(STONES));
        expect("recipe minecraft:stick true", "book BLAST_FURNACE true false", "made 3");
    }

    // A click in the inventory of the player. The slots are its crafting grid.
    private void clickOwn(int slot) throws Exception {
        Wire.Writer w = new Wire.Writer().i32(STEVE).i32(0).i32(0).i32(slot).i32(0).i32(0).text("PICKUP_ALL")
                .i32(0).text("").i32(5);
        for (int i = 0; i < 7; i++) {
            w.bytes(NOTHING);
        }
        fire(22, w);
    }

    private void ownInventory() throws Exception {
        on(InventoryClickEvent.class, e -> {
            boolean mine = e.getClickedInventory() == e.getWhoClicked().getInventory();
            ItemStack item = e.getCurrentItem();
            seen.add(e.getSlotType() + " " + e.getRawSlot() + " " + e.getSlot() + " " + mine + " " + e.getAction()
                    + " " + (item == null ? 0 : item.getAmount()));
        });
        Player steve = Bukkit.getPlayerExact("Steve");
        FakeRust.MENU_VIEWS.remove(STEVE);
        server.run(() -> {
            steve.closeInventory();
            InventoryView view = steve.getOpenInventory();
            assertEquals(InventoryType.CRAFTING, view.getType());
            assertEquals(steve, view.getTopInventory().getHolder());
            assertEquals(48, view.countSlots());
            steve.getInventory().setItem(39, new ItemStack(Material.STONE, 2));
            steve.getInventory().setItem(0, new ItemStack(Material.STONE, 3));
            steve.getInventory().setItem(40, new ItemStack(Material.STONE, 4));
            CraftingInventory grid = (CraftingInventory) view.getTopInventory();
            grid.setMatrix(new ItemStack[] {null, new ItemStack(Material.STONE, 5), null, null});
            assertEquals(4, grid.getMatrix().length);
            return null;
        });
        for (int slot : new int[] {0, 2, 5, 9, 36, 45}) {
            clickOwn(slot);
        }
        expect("RESULT 0 0 false PICKUP_ALL 0", "CRAFTING 2 2 false PICKUP_ALL 5", "ARMOR 5 39 true PICKUP_ALL 2",
                "CONTAINER 9 9 true PICKUP_ALL 0", "QUICKBAR 36 0 true PICKUP_ALL 3",
                "QUICKBAR 45 40 true PICKUP_ALL 4");
        server.run(() -> {
            steve.getInventory().clear();
            return null;
        });
        forget();
    }

    private void creativeAndBundles() throws Exception {
        on(InventoryCreativeEvent.class, e -> {
            seen.add("creative " + e.getSlotType() + " " + e.getRawSlot() + " " + e.getCursor().getAmount());
            e.setCursor(new ItemStack(Material.GOLD_BLOCK, 6));
            e.setResult(e.getRawSlot() < 0 ? Event.Result.DENY : Event.Result.ALLOW);
        });
        on(PlayerBundleItemSelectEvent.class, e -> seen.add("bundle " + e.getRawSlot() + " " + e.getPreviousIndex()
                + " " + e.getSelectedIndex() + " " + e.getDirection() + " " + e.getSelectedItem().getAmount()));
        byte[] outside = fire(221, menu(0).i32(-999).bytes(STONES));
        assertEquals(1, outside[0]);
        Wire.Reader armor = rest(fire(221, menu(0).i32(6).bytes(STONES)));
        assertEquals(6, amount(armor));
        assertEquals(1, armor.i32());
        fire(222, menu(0).i32(9).bytes(GOLD).i32(2).bytes(GOLD).i32(0).bytes(STONES).i32(3));
        fire(222, menu(0).i32(9).bytes(GOLD).i32(-1).bytes(NOTHING).i32(0).bytes(STONES).i32(3));
        expect("creative OUTSIDE -999 3", "creative ARMOR 6 3", "bundle 9 2 0 FORWARD 3", "bundle 9 -1 0 UNKNOWN 3");
    }

    private void slotsAndPlacedEntities() throws Exception {
        on(PlayerInventorySlotChangeEvent.class, e -> {
            seen.add("slot " + e.getRawSlot() + " " + e.getSlot() + " " + e.getNewItemStack().getAmount());
            e.setShouldTriggerAdvancements(false);
        });
        on(PlayerChangeBeaconEffectEvent.class, e -> {
            seen.add("choice " + e.getPrimary().getKey().getKey() + " " + e.getSecondary());
            e.setSecondary(PotionEffectType.REGENERATION);
            e.setConsumeItem(false);
        });
        on(EntityPlaceEvent.class, e -> {
            seen.add("place " + e.getEntityType() + " " + e.getBlockFace() + " " + e.getHand());
            e.setCancelled(true);
        });
        Wire.Writer slot = new Wire.Writer().i32(0).i32(STEVE).i32(36).bytes(NOTHING).bytes(STONES);
        assertEquals(0, rest(fire(223, slot)).i32());
        Wire.Writer choice = new Wire.Writer().i32(0).i32(STEVE);
        spot(choice);
        Wire.Reader picked = rest(fire(224, choice.text("minecraft:speed").text("")));
        assertEquals("minecraft:speed", picked.text());
        assertEquals("minecraft:regeneration", picked.text());
        assertEquals(0, picked.i32());
        Wire.Writer place = new Wire.Writer().i32(0).i32(950).text("minecraft:armor_stand").i64(0).i64(0).i64(0).i32(STEVE);
        spot(place);
        assertEquals(1, fire(225, place.i32(1).i32(0))[0]);
        expect("slot 36 0 3", "choice speed null", "place ARMOR_STAND UP HAND");
    }
}
