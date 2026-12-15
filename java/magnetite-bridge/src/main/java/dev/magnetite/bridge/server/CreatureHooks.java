package dev.magnetite.bridge.server;

import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.entity.EntityConstructEvent;
import io.papermc.paper.event.entity.EntityFertilizeEggEvent;
import io.papermc.paper.event.entity.FishHookStateChangeEvent;
import io.papermc.paper.event.entity.ItemTransportingEntitySortEvent;
import io.papermc.paper.event.entity.ItemTransportingEntityValidateTargetEvent;
import io.papermc.paper.event.entity.SulfurCubeSwallowItemEvent;
import io.papermc.paper.event.entity.WardenAngerChangeEvent;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.block.Block;
import org.bukkit.entity.Entity;
import org.bukkit.entity.FishHook;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.entity.SulfurCube;
import org.bukkit.entity.Warden;
import org.bukkit.event.Event;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemStack;

/** Hook events of what certain mobs and fishing hooks do. */
final class CreatureHooks {

    static final int BOBBER_STATE = 297;
    static final int WARDEN_ANGER = 298;
    static final int CUBE_SWALLOW = 299;
    static final int GOLEM_TARGET = 300;
    static final int GOLEM_SORT = 301;
    static final int FERTILIZE_EGG = 302;
    static final int CONSTRUCT = 303;

    private static final int MOST_ANGER = 150;

    private CreatureHooks() {
    }

    static void add() {
        Hooks.on(BOBBER_STATE, "BOBBER_STATE", CreatureHooks::bobber, FishHookStateChangeEvent::getHandlerList);
        Hooks.on(WARDEN_ANGER, "WARDEN_ANGER", CreatureHooks::anger, WardenAngerChangeEvent::getHandlerList);
        Hooks.on(CUBE_SWALLOW, "CUBE_SWALLOW", CreatureHooks::swallow, SulfurCubeSwallowItemEvent::getHandlerList);
        Hooks.on(GOLEM_TARGET, "GOLEM_TARGET", CreatureHooks::target,
                ItemTransportingEntityValidateTargetEvent::getHandlerList);
        Hooks.on(GOLEM_SORT, "GOLEM_SORT", CreatureHooks::sort, ItemTransportingEntitySortEvent::getHandlerList);
        Hooks.on(FERTILIZE_EGG, "FERTILIZE_EGG", CreatureHooks::egg, EntityFertilizeEggEvent::getHandlerList);
        Hooks.on(CONSTRUCT, "CONSTRUCT", CreatureHooks::construct, EntityConstructEvent::getHandlerList);
    }

    // Hook and new state.
    private static byte[] bobber(EventIn in) {
        Entity entity = in.entity();
        var state = EventIn.named(FishHook.HookState.class, in.text(), FishHook.HookState.UNHOOKED);
        if (entity instanceof FishHook hook) {
            Hooks.call(in, new FishHookStateChangeEvent(hook, state));
        }
        return Hooks.NONE;
    }

    // Warden, target, old and new anger. Result the new anger.
    private static byte[] anger(EventIn in) {
        Entity entity = in.entity();
        Entity target = in.entity();
        int old = in.i32();
        int now = in.i32();
        if (!(entity instanceof Warden warden) || target == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new WardenAngerChangeEvent(warden, target, old, Math.min(now, MOST_ANGER)));
        return EventIn.result(event.isCancelled()).i32(event.getNewAnger()).toBytes();
    }

    // Cube, player, swallowed item and offered item. Result whether the item changed and the item.
    private static byte[] swallow(EventIn in) {
        Entity entity = in.entity();
        Player player = in.player(in.i32());
        ItemStack old = in.item();
        ItemStack offered = in.item();
        if (!(entity instanceof SulfurCube cube) || player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new SulfurCubeSwallowItemEvent(cube, player, old, offered.clone()));
        ItemStack now = event.getNewItem();
        return EventIn.result(event.isCancelled()).i32(now.equals(offered) ? 0 : 1)
                .bytes(ItemCodec.encode(now)).toBytes();
    }

    // Entity and block.
    private static byte[] target(EventIn in) {
        Entity entity = in.entity();
        Block block = in.block();
        if (entity == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new ItemTransportingEntityValidateTargetEvent(entity, block));
        return EventIn.result(!event.isAllowed()).toBytes();
    }

    // Entity, held item and container. Result zero for the usual choice, one for yes and two for no.
    private static byte[] sort(EventIn in) {
        Entity entity = in.entity();
        ItemStack item = in.item();
        if (entity == null || !(in.block().getState(false) instanceof InventoryHolder holder)) {
            return Hooks.NONE;
        }
        Event.Result result = Hooks.call(in,
                new ItemTransportingEntitySortEvent(entity, item, holder.getInventory())).getResult();
        return EventIn.result(false).i32(switch (result) {
            case DEFAULT -> 0;
            case ALLOW -> 1;
            case DENY -> 2;
        }).toBytes();
    }

    // Both parents, the player who fed them, the food and the experience. Result the experience.
    private static byte[] egg(EventIn in) {
        Entity mother = in.entity();
        Entity father = in.entity();
        Player breeder = in.player(in.i32());
        ItemStack food = in.item();
        int experience = in.i32();
        if (!(mother instanceof LivingEntity first) || !(father instanceof LivingEntity second)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new EntityFertilizeEggEvent(first, second, breeder,
                food.isEmpty() ? null : food, experience));
        return EventIn.result(event.isCancelled()).i32(event.getExperience()).toBytes();
    }

    // New entity and the blocks it is made of.
    private static byte[] construct(EventIn in) {
        Entity entity = in.entity();
        List<Block> blocks = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            blocks.add(in.block());
        }
        return entity == null ? Hooks.NONE
                : EventIn.result(Hooks.call(in, new EntityConstructEvent(entity, blocks)).isCancelled()).toBytes();
    }
}
