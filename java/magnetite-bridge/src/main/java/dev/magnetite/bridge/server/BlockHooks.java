package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.block.BlockDestroyEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.BlockInventories;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.KeyLootTable;
import dev.magnetite.bridge.world.MagnetiteBlock;
import dev.magnetite.bridge.world.StateBlockData;
import io.papermc.paper.event.block.BellRevealRaiderEvent;
import io.papermc.paper.event.block.BlockBreakBlockEvent;
import io.papermc.paper.event.block.BlockBreakProgressUpdateEvent;
import io.papermc.paper.event.block.BlockFailedDispenseEvent;
import io.papermc.paper.event.block.BlockPreDispenseEvent;
import io.papermc.paper.event.block.CompostItemEvent;
import io.papermc.paper.event.block.PlayerShearBlockEvent;
import io.papermc.paper.event.block.TargetHitEvent;
import io.papermc.paper.event.entity.EntityCompostItemEvent;
import io.papermc.paper.event.inventory.PrepareHopperTransferEvent;
import io.papermc.paper.event.player.PlayerFlowerPotManipulateEvent;
import io.papermc.paper.event.player.PlayerInsertLecternBookEvent;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.Raider;
import org.bukkit.event.block.BellResonateEvent;
import org.bukkit.event.block.BellRingEvent;
import org.bukkit.event.block.BlockDamageAbortEvent;
import org.bukkit.event.block.BlockDispenseLootEvent;
import org.bukkit.event.block.BlockShearEntityEvent;
import org.bukkit.event.block.CampfireStartEvent;
import org.bukkit.event.block.CauldronLevelChangeEvent;
import org.bukkit.event.block.SculkBloomEvent;
import org.bukkit.event.block.TNTPrimeEvent;
import org.bukkit.event.inventory.HopperInventorySearchEvent;
import org.bukkit.event.inventory.InventoryPickupItemEvent;
import org.bukkit.event.player.PlayerHarvestBlockEvent;
import org.bukkit.inventory.CampfireRecipe;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Recipe;
import org.jspecify.annotations.Nullable;

/** Events about blocks that players and machines use. */
@SuppressWarnings({"deprecation", "removal"})
final class BlockHooks {

    static final int BELL_RING = 174;
    static final int BELL_RESONATE = 175;
    static final int TNT_PRIME = 176;
    static final int BLOCK_DESTROY = 177;
    static final int BLOCK_BREAK_BLOCK = 178;
    static final int CAULDRON = 179;
    static final int COMPOST = 180;
    static final int FLOWER_POT = 181;
    static final int LECTERN_INSERT = 182;
    static final int HARVEST = 183;
    static final int SHEAR_BLOCK = 184;
    static final int DISPENSER_SHEAR = 185;
    static final int PRE_DISPENSE = 186;
    static final int FAILED_DISPENSE = 187;
    static final int DISPENSE_LOOT = 188;
    static final int SCULK_BLOOM = 189;
    static final int HOPPER_PICKUP = 190;
    static final int HOPPER_SEARCH = 191;
    static final int HOPPER_TRANSFER = 192;
    static final int TARGET_HIT = 193;
    static final int COOK_START = 194;
    static final int DAMAGE_ABORT = 195;
    static final int BREAK_PROGRESS = 196;

    private BlockHooks() {
    }

    static void add() {
        Hooks.on(BELL_RING, "BELL_RING", BlockHooks::bellRing, BellRingEvent::getHandlerList);
        Hooks.on(BELL_RESONATE, "BELL_RESONATE", BlockHooks::bellResonate,
                BellResonateEvent::getHandlerList, BellRevealRaiderEvent::getHandlerList);
        Hooks.on(TNT_PRIME, "TNT_PRIME", BlockHooks::tntPrime,
                TNTPrimeEvent::getHandlerList, com.destroystokyo.paper.event.block.TNTPrimeEvent::getHandlerList);
        Hooks.on(BLOCK_DESTROY, "BLOCK_DESTROY", BlockHooks::destroy, BlockDestroyEvent::getHandlerList);
        Hooks.on(BLOCK_BREAK_BLOCK, "BLOCK_BREAK_BLOCK", BlockHooks::breakBlock, BlockBreakBlockEvent::getHandlerList);
        Hooks.on(CAULDRON, "CAULDRON", BlockHooks::cauldron, CauldronLevelChangeEvent::getHandlerList);
        Hooks.on(COMPOST, "COMPOST", BlockHooks::compost,
                CompostItemEvent::getHandlerList, EntityCompostItemEvent::getHandlerList);
        Hooks.on(FLOWER_POT, "FLOWER_POT", BlockHooks::flowerPot, PlayerFlowerPotManipulateEvent::getHandlerList);
        Hooks.on(LECTERN_INSERT, "LECTERN_INSERT", BlockHooks::lecternInsert,
                PlayerInsertLecternBookEvent::getHandlerList);
        Hooks.on(HARVEST, "HARVEST", BlockHooks::harvest, PlayerHarvestBlockEvent::getHandlerList);
        Hooks.on(SHEAR_BLOCK, "SHEAR_BLOCK", BlockHooks::shearBlock, PlayerShearBlockEvent::getHandlerList);
        Hooks.on(DISPENSER_SHEAR, "DISPENSER_SHEAR", BlockHooks::dispenserShear, BlockShearEntityEvent::getHandlerList);
        Hooks.on(PRE_DISPENSE, "PRE_DISPENSE", BlockHooks::preDispense, BlockPreDispenseEvent::getHandlerList);
        Hooks.on(FAILED_DISPENSE, "FAILED_DISPENSE", BlockHooks::failedDispense,
                BlockFailedDispenseEvent::getHandlerList);
        Hooks.on(DISPENSE_LOOT, "DISPENSE_LOOT", BlockHooks::dispenseLoot, BlockDispenseLootEvent::getHandlerList);
        Hooks.on(SCULK_BLOOM, "SCULK_BLOOM", BlockHooks::bloom, SculkBloomEvent::getHandlerList);
        Hooks.on(HOPPER_PICKUP, "HOPPER_PICKUP", BlockHooks::hopperPickup, InventoryPickupItemEvent::getHandlerList);
        Hooks.on(HOPPER_SEARCH, "HOPPER_SEARCH", BlockHooks::hopperSearch, HopperInventorySearchEvent::getHandlerList);
        Hooks.on(HOPPER_TRANSFER, "HOPPER_TRANSFER", BlockHooks::hopperTransfer,
                PrepareHopperTransferEvent::getHandlerList);
        Hooks.on(TARGET_HIT, "TARGET_HIT", BlockHooks::targetHit, TargetHitEvent::getHandlerList);
        Hooks.on(COOK_START, "COOK_START", BlockHooks::cookStart, CampfireStartEvent::getHandlerList);
        Hooks.on(DAMAGE_ABORT, "DAMAGE_ABORT", BlockHooks::damageAbort, BlockDamageAbortEvent::getHandlerList);
        Hooks.on(BREAK_PROGRESS, "BREAK_PROGRESS", BlockHooks::breakProgress,
                BlockBreakProgressUpdateEvent::getHandlerList);
    }

    static List<ItemStack> items(EventIn in) {
        int count = in.i32();
        List<ItemStack> out = new ArrayList<>(Math.max(count, 0));
        for (int i = 0; i < count; i++) {
            out.add(in.item());
        }
        return out;
    }

    // Listeners may leave empty stacks in a list.
    static Wire.Writer items(Wire.Writer out, List<ItemStack> list) {
        List<ItemStack> real = new ArrayList<>(list);
        real.removeIf(stack -> stack == null || stack.isEmpty());
        out.i32(real.size());
        for (ItemStack stack : real) {
            out.bytes(ItemCodec.encode(stack));
        }
        return out;
    }

    static EquipmentSlot hand(int hand) {
        return hand == 0 ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }

    static @Nullable Recipe recipe(String key) {
        NamespacedKey id = key.isEmpty() ? null : NamespacedKey.fromString(key);
        return id == null ? null : ServerRecipes.get(id);
    }

    private static byte[] bellRing(EventIn in) {
        Block bell = in.block();
        BlockFace face = EventIn.face(in.i32());
        var event = new io.papermc.paper.event.block.BellRingEvent(bell, face, in.byId(in.i32()));
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Answers the ids of the raiders that still glow.
    private static byte[] bellResonate(EventIn in) {
        Block bell = in.block();
        List<LivingEntity> raiders = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            if (in.byId(in.i32()) instanceof LivingEntity raider) {
                raiders.add(raider);
            }
        }
        List<LivingEntity> glowing = Hooks.call(in, new BellResonateEvent(bell, raiders)).getResonatedEntities();
        List<Integer> ids = new ArrayList<>();
        for (LivingEntity entity : List.copyOf(glowing)) {
            if (!(entity instanceof Raider raider)
                    || !Hooks.call(in, new BellRevealRaiderEvent(bell, raider)).isCancelled()) {
                ids.add(entity.getEntityId());
            }
        }
        Wire.Writer out = EventIn.result(false).i32(ids.size());
        ids.forEach(out::i32);
        return out.toBytes();
    }

    private static byte[] tntPrime(EventIn in) {
        Block tnt = in.block();
        TNTPrimeEvent.PrimeCause cause = EventIn.named(TNTPrimeEvent.PrimeCause.class, in.text(),
                TNTPrimeEvent.PrimeCause.REDSTONE);
        Entity by = in.byId(in.i32());
        Block source = in.flag() ? in.block() : null;
        TNTPrimeEvent event = Hooks.call(in, new TNTPrimeEvent(tnt, cause, by, source));
        var reason = switch (cause) {
            case FIRE -> com.destroystokyo.paper.event.block.TNTPrimeEvent.PrimeReason.FIRE;
            case REDSTONE -> com.destroystokyo.paper.event.block.TNTPrimeEvent.PrimeReason.REDSTONE;
            case EXPLOSION -> com.destroystokyo.paper.event.block.TNTPrimeEvent.PrimeReason.EXPLOSION;
            case PROJECTILE -> com.destroystokyo.paper.event.block.TNTPrimeEvent.PrimeReason.PROJECTILE;
            case PLAYER, DISPENSER -> com.destroystokyo.paper.event.block.TNTPrimeEvent.PrimeReason.ITEM;
            case BLOCK_BREAK -> null;
        };
        if (event.isCancelled() || reason == null) {
            return EventIn.result(event.isCancelled()).toBytes();
        }
        var paper = Hooks.call(in, new com.destroystokyo.paper.event.block.TNTPrimeEvent(tnt, reason, by));
        return EventIn.result(paper.isCancelled()).toBytes();
    }

    private static byte[] destroy(EventIn in) {
        Block block = in.block();
        BlockDestroyEvent event = new BlockDestroyEvent(block, in.data(in.i32()), in.data(in.i32()), in.i32(), in.flag());
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).i32(StateBlockData.stateOf(event.getEffectBlock()))
                .i32(event.getExpToDrop()).i32(event.willDrop() ? 1 : 0).i32(event.playEffect() ? 1 : 0).toBytes();
    }

    private static byte[] breakBlock(EventIn in) {
        Block block = in.block();
        Block source = in.block();
        int exp = in.i32();
        BlockBreakBlockEvent event = new BlockBreakBlockEvent(block, source, items(in));
        event.setExpToDrop(exp);
        Hooks.call(in, event);
        return items(EventIn.result(false).i32(event.getExpToDrop()), event.getDrops()).toBytes();
    }

    private static byte[] cauldron(EventIn in) {
        Block block = in.block();
        int state = in.i32();
        Entity by = in.byId(in.i32());
        CauldronLevelChangeEvent event = new CauldronLevelChangeEvent(block, by,
                EventIn.named(CauldronLevelChangeEvent.ChangeReason.class, in.text(),
                        CauldronLevelChangeEvent.ChangeReason.UNKNOWN), in.state(block, state));
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).i32(EventIn.stateOf(event.getNewState())).toBytes();
    }

    private static byte[] compost(EventIn in) {
        Block block = in.block();
        ItemStack item = in.item();
        int levels = in.i32();
        Entity by = in.byId(in.i32());
        CompostItemEvent event = by == null ? new CompostItemEvent(block, item, levels)
                : new EntityCompostItemEvent(by, block, item, levels);
        Hooks.call(in, event);
        boolean cancelled = event instanceof EntityCompostItemEvent entity && entity.isCancelled();
        return EventIn.result(cancelled).i32(event.getLevelsToRaise()).toBytes();
    }

    private static byte[] flowerPot(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        var event = new PlayerFlowerPotManipulateEvent(player, in.block(), in.item(), in.flag());
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    private static byte[] lecternInsert(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerInsertLecternBookEvent(player, in.block(), in.item()));
        return EventIn.result(event.isCancelled()).bytes(ItemCodec.encode(event.getBook())).toBytes();
    }

    private static byte[] harvest(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Block block = in.block();
        EquipmentSlot hand = hand(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerHarvestBlockEvent(player, block, hand, items(in)));
        return items(EventIn.result(event.isCancelled()), event.getItemsHarvested()).toBytes();
    }

    private static byte[] shearBlock(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Block block = in.block();
        ItemStack tool = in.item();
        EquipmentSlot hand = hand(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerShearBlockEvent(player, block, tool, hand, items(in)));
        return items(EventIn.result(event.isCancelled()), event.getDrops()).toBytes();
    }

    private static byte[] dispenserShear(EventIn in) {
        Block block = in.block();
        Entity entity = in.byId(in.i32());
        ItemStack tool = in.item();
        if (entity == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new BlockShearEntityEvent(block, entity, tool, items(in)));
        return items(EventIn.result(event.isCancelled()), event.getDrops()).toBytes();
    }

    private static byte[] preDispense(EventIn in) {
        var event = Hooks.call(in, new BlockPreDispenseEvent(in.block(), in.item(), in.i32()));
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] failedDispense(EventIn in) {
        var event = Hooks.call(in, new BlockFailedDispenseEvent(in.block()));
        return EventIn.result(false).i32(event.shouldPlayEffect() ? 1 : 0).toBytes();
    }

    private static byte[] dispenseLoot(EventIn in) {
        Block block = in.block();
        MagnetitePlayer player = in.player(in.i32());
        NamespacedKey table = NamespacedKey.fromString(in.text());
        if (table == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new BlockDispenseLootEvent(player, block, items(in), new KeyLootTable(table)));
        return items(EventIn.result(event.isCancelled()), event.getDispensedLoot()).toBytes();
    }

    private static byte[] bloom(EventIn in) {
        SculkBloomEvent event = Hooks.call(in, new SculkBloomEvent(in.block(), in.i32()));
        return EventIn.result(event.isCancelled()).i32(event.getCharge()).toBytes();
    }

    // A container block or a cart with slots.
    private static @Nullable Inventory container(EventIn in) {
        if (in.flag()) {
            return BlockInventories.at(in.block());
        }
        return in.byId(in.i32()) instanceof InventoryHolder cart ? cart.getInventory() : null;
    }

    private static byte[] hopperPickup(EventIn in) {
        Inventory hopper = container(in);
        if (hopper == null || !(in.byId(in.i32()) instanceof Item item)) {
            return Hooks.NONE;
        }
        return EventIn.result(Hooks.call(in, new InventoryPickupItemEvent(hopper, item)).isCancelled()).toBytes();
    }

    // Answers nothing new or the place of another container.
    private static byte[] hopperSearch(EventIn in) {
        Block hopper = in.block();
        MagnetiteBlock searched = in.block();
        var type = in.flag() ? HopperInventorySearchEvent.ContainerType.SOURCE
                : HopperInventorySearchEvent.ContainerType.DESTINATION;
        Inventory found = in.flag() ? container(in) : null;
        Inventory now = Hooks.call(in, new HopperInventorySearchEvent(found, type, hopper, searched)).getInventory();
        if (now == found) {
            return Hooks.NONE;
        }
        Location at = now == null ? null : now.getLocation();
        if (at == null) {
            return EventIn.result(false).i32(1).toBytes();
        }
        return EventIn.result(false).i32(2).i32(at.getBlockX()).i32(at.getBlockY()).i32(at.getBlockZ()).toBytes();
    }

    private static byte[] hopperTransfer(EventIn in) {
        Inventory source = container(in);
        Inventory target = container(in);
        if (source == null || target == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PrepareHopperTransferEvent(source, target, in.flag()));
        List<Integer> denied = new ArrayList<>();
        for (int i = 0; i < source.getSize(); i++) {
            if (!event.isSlotAllowed(i)) {
                denied.add(i);
            }
        }
        Wire.Writer out = EventIn.result(false).i32(denied.size());
        denied.forEach(out::i32);
        return out.toBytes();
    }

    private static byte[] targetHit(EventIn in) {
        Entity entity = in.byId(in.i32());
        Block block = in.block();
        BlockFace face = EventIn.face(in.i32());
        if (!(entity instanceof Projectile projectile)) {
            return Hooks.NONE;
        }
        TargetHitEvent event = Hooks.call(in, new TargetHitEvent(projectile, block, face, in.i32()));
        return EventIn.result(event.isCancelled()).i32(event.getSignalStrength()).toBytes();
    }

    private static byte[] cookStart(EventIn in) {
        Block block = in.block();
        ItemStack source = in.item();
        if (!(recipe(in.text()) instanceof CampfireRecipe recipe)) {
            return Hooks.NONE;
        }
        CampfireStartEvent event = new CampfireStartEvent(block, source, recipe);
        event.setTotalCookTime(in.i32());
        return EventIn.result(false).i32(Hooks.call(in, event).getTotalCookTime()).toBytes();
    }

    private static byte[] damageAbort(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        if (player != null) {
            Hooks.call(in, new BlockDamageAbortEvent(player, in.block(), in.item()));
        }
        return Hooks.NONE;
    }

    private static byte[] breakProgress(EventIn in) {
        Entity entity = in.byId(in.i32());
        if (entity != null) {
            Hooks.call(in, new BlockBreakProgressUpdateEvent(in.block(), (float) in.f64(), entity));
        }
        return Hooks.NONE;
    }
}
