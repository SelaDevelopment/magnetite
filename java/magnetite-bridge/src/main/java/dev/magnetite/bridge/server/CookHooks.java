package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.block.BeaconEffectEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.BlockInventories;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.block.BeaconActivatedEvent;
import io.papermc.paper.event.block.BeaconDeactivatedEvent;
import io.papermc.paper.event.block.DragonEggFormEvent;
import io.papermc.paper.event.block.VaultChangeStateEvent;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import org.bukkit.GameEvent;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Block;
import org.bukkit.block.data.type.Vault;
import org.bukkit.entity.Entity;
import org.bukkit.event.block.BlockCookEvent;
import org.bukkit.event.block.BlockExpEvent;
import org.bukkit.event.block.BlockFormEvent;
import org.bukkit.event.block.BlockReceiveGameEvent;
import org.bukkit.event.block.BrewingStartEvent;
import org.bukkit.event.block.InventoryBlockStartEvent;
import org.bukkit.event.block.VaultDisplayItemEvent;
import org.bukkit.event.inventory.BrewEvent;
import org.bukkit.event.inventory.BrewingStandFuelEvent;
import org.bukkit.event.inventory.FurnaceExtractEvent;
import org.bukkit.event.inventory.FurnaceStartSmeltEvent;
import org.bukkit.inventory.BrewerInventory;
import org.bukkit.inventory.CookingRecipe;
import org.bukkit.inventory.ItemStack;
import org.bukkit.potion.PotionEffect;

/** Events about blocks that work on their own. */
@SuppressWarnings({"deprecation", "removal"})
final class CookHooks {

    static final int CAMPFIRE_COOK = 197;
    static final int SMELT_START = 198;
    static final int BREW_START = 199;
    static final int BREW = 200;
    static final int BREW_FUEL = 201;
    static final int FURNACE_EXP = 202;
    static final int BEACON_STATE = 203;
    static final int BEACON_EFFECT = 204;
    static final int EGG_FORM = 205;
    static final int HEARD = 206;
    static final int VAULT_STATE = 207;
    static final int VAULT_ITEM = 208;

    private CookHooks() {
    }

    static void add() {
        Hooks.on(CAMPFIRE_COOK, "CAMPFIRE_COOK", CookHooks::campfireCook, BlockCookEvent::getHandlerList);
        Hooks.on(SMELT_START, "SMELT_START", CookHooks::smeltStart, InventoryBlockStartEvent::getHandlerList);
        Hooks.on(BREW_START, "BREW_START", CookHooks::brewStart, InventoryBlockStartEvent::getHandlerList);
        Hooks.on(BREW, "BREW", CookHooks::brew, BrewEvent::getHandlerList);
        Hooks.on(BREW_FUEL, "BREW_FUEL", CookHooks::brewFuel, BrewingStandFuelEvent::getHandlerList);
        Hooks.on(FURNACE_EXP, "FURNACE_EXP", CookHooks::furnaceExp, BlockExpEvent::getHandlerList);
        Hooks.on(BEACON_STATE, "BEACON_STATE", CookHooks::beaconState,
                BeaconActivatedEvent::getHandlerList, BeaconDeactivatedEvent::getHandlerList);
        Hooks.on(BEACON_EFFECT, "BEACON_EFFECT", CookHooks::beaconEffect, BeaconEffectEvent::getHandlerList);
        Hooks.on(EGG_FORM, "EGG_FORM", CookHooks::eggForm, BlockFormEvent::getHandlerList);
        Hooks.on(HEARD, "HEARD", CookHooks::heard, BlockReceiveGameEvent::getHandlerList);
        Hooks.on(VAULT_STATE, "VAULT_STATE", CookHooks::vaultState, VaultChangeStateEvent::getHandlerList);
        Hooks.on(VAULT_ITEM, "VAULT_ITEM", CookHooks::vaultItem, VaultDisplayItemEvent::getHandlerList);
    }

    private static byte[] campfireCook(EventIn in) {
        Block block = in.block();
        ItemStack source = in.item();
        ItemStack result = in.item();
        CookingRecipe<?> recipe = BlockHooks.recipe(in.text()) instanceof CookingRecipe<?> cooking ? cooking : null;
        BlockCookEvent event = Hooks.call(in, new BlockCookEvent(block, source, result, recipe));
        return EventIn.result(event.isCancelled()).bytes(ItemCodec.encode(event.getResult())).toBytes();
    }

    private static byte[] smeltStart(EventIn in) {
        Block block = in.block();
        ItemStack source = in.item();
        if (!(BlockHooks.recipe(in.text()) instanceof CookingRecipe<?> recipe)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new FurnaceStartSmeltEvent(block, source, recipe, in.i32()));
        return EventIn.result(false).i32(event.getTotalCookTime()).toBytes();
    }

    private static byte[] brewStart(EventIn in) {
        BrewingStartEvent event = Hooks.call(in, new BrewingStartEvent(in.block(), in.item(), in.i32()));
        return EventIn.result(false).i32(event.getBrewingTime()).i32(event.getRecipeBrewTime()).toBytes();
    }

    private static byte[] brew(EventIn in) {
        Block block = in.block();
        int fuel = in.i32();
        List<ItemStack> results = BlockHooks.items(in);
        if (!(BlockInventories.at(block) instanceof BrewerInventory contents)) {
            return Hooks.NONE;
        }
        BrewEvent event = Hooks.call(in, new BrewEvent(block, contents, results, fuel));
        List<ItemStack> now = new ArrayList<>(event.getResults());
        Wire.Writer out = EventIn.result(event.isCancelled()).i32(now.size());
        now.forEach(stack -> out.bytes(ItemCodec.encode(stack)));
        return out.toBytes();
    }

    private static byte[] brewFuel(EventIn in) {
        BrewingStandFuelEvent event = Hooks.call(in, new BrewingStandFuelEvent(in.block(), in.item(), in.i32()));
        return EventIn.result(event.isCancelled()).i32(event.getFuelPower()).i32(event.isConsuming() ? 1 : 0).toBytes();
    }

    private static byte[] furnaceExp(EventIn in) {
        Block block = in.block();
        int xp = in.i32();
        MagnetitePlayer player = in.player(in.i32());
        BlockExpEvent event;
        if (player == null) {
            event = new BlockExpEvent(block, xp);
        } else {
            ItemStack taken = in.item();
            event = new FurnaceExtractEvent(player, block, taken, taken.getAmount(), xp);
        }
        return EventIn.result(false).i32(Hooks.call(in, event).getExpToDrop()).toBytes();
    }

    private static byte[] beaconState(EventIn in) {
        Block beacon = in.block();
        Hooks.call(in, in.flag() ? new BeaconActivatedEvent(beacon) : new BeaconDeactivatedEvent(beacon));
        return Hooks.NONE;
    }

    private static byte[] beaconEffect(EventIn in) {
        Block beacon = in.block();
        MagnetitePlayer player = in.player(in.i32());
        boolean primary = in.flag();
        PotionEffect effect = EntityHookEvents.potionOf(in);
        if (player == null || effect == null) {
            return Hooks.NONE;
        }
        BeaconEffectEvent event = Hooks.call(in, new BeaconEffectEvent(beacon, effect, player, primary));
        PotionEffect now = event.getEffect();
        return EventIn.result(event.isCancelled()).text(now.getType().getKey().toString()).i32(now.getDuration())
                .i32(now.getAmplifier()).i32(now.isAmbient() ? 1 : 0).i32(now.hasParticles() ? 1 : 0)
                .i32(now.hasIcon() ? 1 : 0).toBytes();
    }

    // Only the first dragon leaves an egg unless a plugin wants more.
    private static byte[] eggForm(EventIn in) {
        Block block = in.block();
        var event = new DragonEggFormEvent(block, in.state(block, in.i32()), in.world.getEnderDragonBattle());
        event.setCancelled(in.flag());
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).i32(EventIn.stateOf(event.getNewState())).toBytes();
    }

    private static byte[] heard(EventIn in) {
        Block block = in.block();
        NamespacedKey key = NamespacedKey.fromString(in.text());
        GameEvent heard = key == null ? null : Registry.GAME_EVENT.get(key);
        Entity source = in.byId(in.i32());
        boolean able = in.flag();
        if (heard == null) {
            return EventIn.result(!able).toBytes();
        }
        BlockReceiveGameEvent event = new BlockReceiveGameEvent(heard, block, source);
        event.setCancelled(!able);
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    private static Vault.State vault(String name) {
        return EventIn.named(Vault.State.class, name.toUpperCase(Locale.ROOT), Vault.State.INACTIVE);
    }

    private static byte[] vaultState(EventIn in) {
        Block block = in.block();
        MagnetitePlayer player = in.player(in.i32());
        var event = new VaultChangeStateEvent(block, player, vault(in.text()), vault(in.text()));
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    private static byte[] vaultItem(EventIn in) {
        VaultDisplayItemEvent event = Hooks.call(in, new VaultDisplayItemEvent(in.block(), in.item()));
        return EventIn.result(event.isCancelled()).bytes(ItemCodec.encode(event.getDisplayItem())).toBytes();
    }
}
