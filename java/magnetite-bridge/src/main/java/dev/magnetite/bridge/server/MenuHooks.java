package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.block.AnvilDamagedEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.block.BlockLockCheckEvent;
import io.papermc.paper.event.inventory.ItemCraftedEvent;
import io.papermc.paper.event.inventory.PlayerBundleItemSelectEvent;
import io.papermc.paper.event.player.PlayerChangeBeaconEffectEvent;
import io.papermc.paper.event.player.PlayerInventorySlotChangeEvent;
import io.papermc.paper.event.player.PlayerLecternPageChangeEvent;
import io.papermc.paper.event.player.PlayerLoomPatternSelectEvent;
import io.papermc.paper.event.player.PlayerOpenSignEvent;
import io.papermc.paper.event.player.PlayerSignCommandPreprocessEvent;
import io.papermc.paper.event.player.PlayerStonecutterRecipeSelectEvent;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.registry.RegistryKey;
import java.util.HashSet;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.sound.Sound;
import net.kyori.adventure.text.Component;
import org.bukkit.Keyed;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Block;
import org.bukkit.block.Lectern;
import org.bukkit.block.Sign;
import org.bukkit.block.banner.PatternType;
import org.bukkit.block.sign.Side;
import org.bukkit.entity.Entity;
import org.bukkit.event.Event;
import org.bukkit.event.entity.EntityPlaceEvent;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.event.inventory.InventoryCreativeEvent;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.event.inventory.TradeSelectEvent;
import org.bukkit.event.player.PlayerCommandPreprocessEvent;
import org.bukkit.event.player.PlayerRecipeBookClickEvent;
import org.bukkit.event.player.PlayerRecipeBookSettingsChangeEvent;
import org.bukkit.event.player.PlayerSignOpenEvent;
import org.bukkit.event.player.PlayerTakeLecternBookEvent;
import org.bukkit.inventory.InventoryView;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.LecternInventory;
import org.bukkit.inventory.LoomInventory;
import org.bukkit.inventory.Recipe;
import org.bukkit.inventory.StonecutterInventory;
import org.bukkit.inventory.StonecuttingRecipe;
import org.bukkit.inventory.view.MerchantView;
import org.bukkit.potion.PotionEffectType;
import org.jspecify.annotations.Nullable;

/** Events about menus, signs and what players place. */
@SuppressWarnings({"deprecation", "removal"})
final class MenuHooks {

    static final int LOCK_CHECK = 209;
    static final int ANVIL_WEAR = 210;
    static final int LECTERN_PAGE = 211;
    static final int LECTERN_TAKE = 212;
    static final int SIGN_OPEN = 213;
    static final int SIGN_COMMAND = 214;
    static final int RECIPE_CLICK = 215;
    static final int RECIPE_BOOK = 216;
    static final int TRADE_SELECT = 217;
    static final int LOOM_PATTERN = 218;
    static final int STONECUTTER_PICK = 219;
    static final int ITEM_CRAFTED = 220;
    static final int CREATIVE_SLOT = 221;
    static final int BUNDLE_SELECT = 222;
    static final int SLOT_CHANGE = 223;
    static final int BEACON_CHOICE = 224;
    static final int ENTITY_PLACE = 225;

    private static final Sound LOCKED = Sound.sound(Key.key("block.chest.locked"), Sound.Source.BLOCK, 1f, 1f);

    private MenuHooks() {
    }

    static void add() {
        Hooks.on(LOCK_CHECK, "LOCK_CHECK", MenuHooks::lockCheck, BlockLockCheckEvent::getHandlerList);
        Hooks.on(ANVIL_WEAR, "ANVIL_WEAR", MenuHooks::anvilWear, AnvilDamagedEvent::getHandlerList);
        Hooks.on(LECTERN_PAGE, "LECTERN_PAGE", MenuHooks::lecternPage, PlayerLecternPageChangeEvent::getHandlerList);
        Hooks.on(LECTERN_TAKE, "LECTERN_TAKE", MenuHooks::lecternTake, PlayerTakeLecternBookEvent::getHandlerList);
        Hooks.on(SIGN_OPEN, "SIGN_OPEN", MenuHooks::signOpen,
                PlayerOpenSignEvent::getHandlerList, PlayerSignOpenEvent::getHandlerList);
        Hooks.on(SIGN_COMMAND, "SIGN_COMMAND", MenuHooks::signCommand, PlayerCommandPreprocessEvent::getHandlerList);
        Hooks.on(RECIPE_CLICK, "RECIPE_CLICK", MenuHooks::recipeClick,
                com.destroystokyo.paper.event.player.PlayerRecipeBookClickEvent::getHandlerList,
                PlayerRecipeBookClickEvent::getHandlerList);
        Hooks.on(RECIPE_BOOK, "RECIPE_BOOK", MenuHooks::recipeBook, PlayerRecipeBookSettingsChangeEvent::getHandlerList);
        Hooks.on(TRADE_SELECT, "TRADE_SELECT", MenuHooks::tradeSelect, TradeSelectEvent::getHandlerList);
        Hooks.on(LOOM_PATTERN, "LOOM_PATTERN", MenuHooks::loomPattern, PlayerLoomPatternSelectEvent::getHandlerList);
        Hooks.on(STONECUTTER_PICK, "STONECUTTER_PICK", MenuHooks::stonecutterPick,
                PlayerStonecutterRecipeSelectEvent::getHandlerList);
        Hooks.on(ITEM_CRAFTED, "ITEM_CRAFTED", MenuHooks::itemCrafted, ItemCraftedEvent::getHandlerList);
        Hooks.on(CREATIVE_SLOT, "CREATIVE_SLOT", MenuHooks::creativeSlot, InventoryClickEvent::getHandlerList);
        Hooks.on(BUNDLE_SELECT, "BUNDLE_SELECT", MenuHooks::bundleSelect, PlayerBundleItemSelectEvent::getHandlerList);
        Hooks.on(SLOT_CHANGE, "SLOT_CHANGE", MenuHooks::slotChange, PlayerInventorySlotChangeEvent::getHandlerList);
        Hooks.on(BEACON_CHOICE, "BEACON_CHOICE", MenuHooks::beaconChoice, PlayerChangeBeaconEffectEvent::getHandlerList);
        Hooks.on(ENTITY_PLACE, "ENTITY_PLACE", MenuHooks::entityPlace, EntityPlaceEvent::getHandlerList);
    }

    // The player, the menu code and the slots of an open menu.
    private static @Nullable InventoryView view(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        int code = in.i32();
        byte[][] own = MenuEventViews.slots(in.in);
        return player == null ? null : MenuEventViews.shown(player, false, code, own);
    }

    private static MagnetitePlayer player(InventoryView view) {
        return (MagnetitePlayer) view.getPlayer();
    }

    private static byte[] lockCheck(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        Block block = in.block();
        var event = Hooks.call(in, new BlockLockCheckEvent(block, player, Text.fromJson(in.text()), LOCKED));
        int result = switch (event.getResult()) {
            case ALLOW -> 1;
            case DENY -> 2;
            case DEFAULT -> 0;
        };
        boolean custom = event.isUsingCustomKeyItemStack();
        Component message = event.getLockedMessage();
        Sound sound = event.getLockedSound();
        Wire.Writer out = EventIn.result(false).i32(result).i32(custom ? 1 : 0)
                .bytes(ItemCodec.encode(custom ? event.getKeyItem() : null))
                .text(message == null ? "" : Text.toJson(message))
                .text(sound == null ? "" : sound.name().asString());
        EventIn.dbl(out, sound == null ? 1 : sound.volume());
        return EventIn.dbl(out, sound == null ? 1 : sound.pitch()).toBytes();
    }

    private static byte[] anvilWear(EventIn in) {
        InventoryView view = view(in);
        in.block();
        Material next = switch (in.i32()) {
            case 1 -> Material.CHIPPED_ANVIL;
            case 2 -> Material.DAMAGED_ANVIL;
            default -> null;
        };
        if (view == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new AnvilDamagedEvent(view, next == null ? null : next.createBlockData()));
        return EventIn.result(event.isCancelled()).i32(event.getDamageState().ordinal()).toBytes();
    }

    private static byte[] lecternPage(EventIn in) {
        InventoryView view = view(in);
        Block block = in.block();
        int before = in.i32();
        int next = in.i32();
        if (view == null || !(view.getTopInventory() instanceof LecternInventory top)
                || !(block.getState() instanceof Lectern lectern)) {
            return Hooks.NONE;
        }
        var way = next < before ? PlayerLecternPageChangeEvent.PageChangeDirection.LEFT
                : PlayerLecternPageChangeEvent.PageChangeDirection.RIGHT;
        ItemStack book = top.getItem(0);
        var event = new PlayerLecternPageChangeEvent(player(view), top, lectern,
                book == null ? ItemStack.empty() : book, way, before, next);
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).i32(event.getNewPage()).toBytes();
    }

    private static byte[] lecternTake(EventIn in) {
        InventoryView view = view(in);
        Block block = in.block();
        if (view == null || !(view.getTopInventory() instanceof LecternInventory top)
                || !(block.getState() instanceof Lectern lectern)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerTakeLecternBookEvent(player(view), top, lectern));
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static Side side(EventIn in) {
        return in.flag() ? Side.FRONT : Side.BACK;
    }

    private static byte[] signOpen(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Block block = in.block();
        Side side = side(in);
        String cause = in.text();
        if (player == null || !(block.getState() instanceof Sign sign)) {
            return Hooks.NONE;
        }
        var paper = Hooks.call(in, new PlayerOpenSignEvent(player, sign, side,
                EventIn.named(PlayerOpenSignEvent.Cause.class, cause, PlayerOpenSignEvent.Cause.UNKNOWN)));
        if (paper.isCancelled()) {
            return EventIn.result(true).toBytes();
        }
        var event = Hooks.call(in, new PlayerSignOpenEvent(player, sign, side,
                EventIn.named(PlayerSignOpenEvent.Cause.class, cause, PlayerSignOpenEvent.Cause.UNKNOWN)));
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] signCommand(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Block block = in.block();
        Side side = side(in);
        String line = in.text();
        if (player == null || !(block.getState() instanceof Sign sign)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerSignCommandPreprocessEvent(player, line,
                new HashSet<>(in.server.getOnlinePlayers()), sign, side));
        return EventIn.result(event.isCancelled()).text(event.getMessage()).toBytes();
    }

    private static byte[] recipeClick(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        NamespacedKey key = NamespacedKey.fromString(in.text());
        boolean all = in.flag();
        if (player == null || key == null) {
            return Hooks.NONE;
        }
        var first = Hooks.call(in,
                new com.destroystokyo.paper.event.player.PlayerRecipeBookClickEvent(player, key, all));
        if (first.isCancelled()) {
            return EventIn.result(true).toBytes();
        }
        key = first.getRecipe();
        all = first.isMakeAll();
        Recipe recipe = ServerRecipes.get(key);
        if (recipe != null) {
            var event = Hooks.call(in, new PlayerRecipeBookClickEvent(player, recipe, all));
            key = event.getRecipe() instanceof Keyed now ? now.getKey() : key;
            all = event.isShiftClick();
        }
        return EventIn.result(false).text(key.toString()).i32(all ? 1 : 0).toBytes();
    }

    private static byte[] recipeBook(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        var type = switch (in.i32()) {
            case 1 -> PlayerRecipeBookSettingsChangeEvent.RecipeBookType.FURNACE;
            case 2 -> PlayerRecipeBookSettingsChangeEvent.RecipeBookType.BLAST_FURNACE;
            case 3 -> PlayerRecipeBookSettingsChangeEvent.RecipeBookType.SMOKER;
            default -> PlayerRecipeBookSettingsChangeEvent.RecipeBookType.CRAFTING;
        };
        if (player != null) {
            Hooks.call(in, new PlayerRecipeBookSettingsChangeEvent(player, type, in.flag(), in.flag()));
        }
        return Hooks.NONE;
    }

    private static byte[] tradeSelect(EventIn in) {
        if (!(view(in) instanceof MerchantView trades)) {
            return Hooks.NONE;
        }
        return EventIn.result(Hooks.call(in, new TradeSelectEvent(trades, in.i32())).isCancelled()).toBytes();
    }

    private static byte[] loomPattern(EventIn in) {
        InventoryView view = view(in);
        var patterns = RegistryAccess.registryAccess().getRegistry(RegistryKey.BANNER_PATTERN);
        NamespacedKey key = NamespacedKey.fromString(in.text());
        PatternType pattern = key == null ? null : patterns.get(key);
        if (view == null || pattern == null || !(view.getTopInventory() instanceof LoomInventory loom)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerLoomPatternSelectEvent(player(view), loom, pattern));
        NamespacedKey now = patterns.getKey(event.getPatternType());
        return EventIn.result(event.isCancelled()).text((now == null ? key : now).toString()).toBytes();
    }

    private static byte[] stonecutterPick(EventIn in) {
        InventoryView view = view(in);
        if (view == null || !(view.getTopInventory() instanceof StonecutterInventory cutter)
                || !(BlockHooks.recipe(in.text()) instanceof StonecuttingRecipe recipe)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerStonecutterRecipeSelectEvent(player(view), cutter, recipe));
        return EventIn.result(event.isCancelled()).text(event.getStonecuttingRecipe().getKey().toString()).toBytes();
    }

    private static byte[] itemCrafted(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        if (player != null) {
            Hooks.call(in, new ItemCraftedEvent(player, in.item()));
        }
        return Hooks.NONE;
    }

    private static byte[] creativeSlot(EventIn in) {
        InventoryView view = view(in);
        int slot = in.i32();
        if (view == null) {
            return Hooks.NONE;
        }
        InventoryType.SlotType type;
        if (slot < 0) {
            type = InventoryType.SlotType.OUTSIDE;
        } else if (slot >= 36) {
            type = InventoryType.SlotType.QUICKBAR;
        } else {
            type = slot >= 5 && slot < 9 ? InventoryType.SlotType.ARMOR : InventoryType.SlotType.CONTAINER;
        }
        InventoryCreativeEvent event = Hooks.call(in, new InventoryCreativeEvent(view, type, slot, in.item()));
        return EventIn.result(event.getResult() == Event.Result.DENY).bytes(ItemCodec.encode(event.getCursor()))
                .i32(event.getResult() == Event.Result.ALLOW ? 1 : 0).toBytes();
    }

    private static PlayerBundleItemSelectEvent.Direction way(int from, int to, int size) {
        if (from < 0 || to < 0 || size < 2) {
            return PlayerBundleItemSelectEvent.Direction.UNKNOWN;
        }
        boolean next = size == 2 ? to > from : to == (from + 1) % size;
        boolean back = size == 2 ? to < from : from == (to + 1) % size;
        if (next) {
            return PlayerBundleItemSelectEvent.Direction.FORWARD;
        }
        return back ? PlayerBundleItemSelectEvent.Direction.BACKWARD : PlayerBundleItemSelectEvent.Direction.UNKNOWN;
    }

    private static byte[] bundleSelect(EventIn in) {
        InventoryView view = view(in);
        int slot = in.i32();
        ItemStack bundle = in.item();
        int from = in.i32();
        ItemStack before = in.item();
        int to = in.i32();
        ItemStack now = in.item();
        if (view != null) {
            Hooks.call(in, new PlayerBundleItemSelectEvent(view, bundle, slot, before, now, from, to,
                    way(from, to, in.i32())));
        }
        return Hooks.NONE;
    }

    private static byte[] slotChange(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerInventorySlotChangeEvent(player, in.i32(), in.item(), in.item()));
        return EventIn.result(false).i32(event.shouldTriggerAdvancements() ? 1 : 0).toBytes();
    }

    private static @Nullable PotionEffectType effect(String name) {
        NamespacedKey key = name.isEmpty() ? null : NamespacedKey.fromString(name);
        return key == null ? null : Registry.EFFECT.get(key);
    }

    private static String name(@Nullable PotionEffectType effect) {
        return effect == null ? "" : effect.getKey().toString();
    }

    private static byte[] beaconChoice(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Block beacon = in.block();
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in,
                new PlayerChangeBeaconEffectEvent(player, effect(in.text()), effect(in.text()), beacon));
        return EventIn.result(event.isCancelled()).text(name(event.getPrimary())).text(name(event.getSecondary()))
                .i32(event.willConsumeItem() ? 1 : 0).toBytes();
    }

    private static byte[] entityPlace(EventIn in) {
        Entity entity = in.entity();
        MagnetitePlayer player = in.player(in.i32());
        if (entity == null) {
            return Hooks.NONE;
        }
        Block block = in.block();
        var event = new EntityPlaceEvent(entity, player, block, EventIn.face(in.i32()), BlockHooks.hand(in.i32()));
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }
}
