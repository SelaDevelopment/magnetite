// Magnetite class under the CraftBukkit name plugins look up. Not Paper or Mojang code.
package org.bukkit.craftbukkit.event;

import dev.magnetite.bridge.vanilla.LiveEntity;
import dev.magnetite.bridge.vanilla.LivePlayer;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.player.Player;
import org.bukkit.block.BlockState;
import org.bukkit.craftbukkit.block.CraftBlock;
import org.bukkit.craftbukkit.inventory.CraftItemStack;
import org.bukkit.event.block.BlockMultiPlaceEvent;
import org.bukkit.event.block.BlockPlaceEvent;
import org.bukkit.event.entity.EntityTargetEvent;
import org.bukkit.event.entity.EntityTargetLivingEntityEvent;
import org.bukkit.event.inventory.InventoryCloseEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Fires events for plugins that work with Minecraft's own classes. */
public final class CraftEventFactory {

    private CraftEventFactory() {
    }

    /** Closes the menu of a player for plugins and leaves the client to the caller. */
    public static void handleInventoryCloseEvent(Player human) {
        handleInventoryCloseEvent(human, InventoryCloseEvent.Reason.UNKNOWN);
    }

    /** Closes the menu of a player for plugins and leaves the client to the caller. */
    public static void handleInventoryCloseEvent(Player human, InventoryCloseEvent.Reason reason) {
        if (human instanceof LivePlayer player) {
            player.endMenu(reason);
        }
    }

    private static ItemStack held(Player player, InteractionHand hand) {
        return CraftItemStack.asBukkitCopy(player.getItemInHand(hand));
    }

    private static EquipmentSlot slot(InteractionHand hand) {
        return hand == InteractionHand.MAIN_HAND ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }

    private static org.bukkit.entity.Player bukkit(Player player) {
        return (org.bukkit.entity.Player) LiveEntity.bukkit(player);
    }

    /** Tells plugins that a player placed a block. */
    public static BlockPlaceEvent callBlockPlaceEvent(ServerLevel level, Player player, InteractionHand hand,
            BlockState replacedSnapshot, BlockPos clickedPos) {
        BlockPlaceEvent event = new BlockPlaceEvent(replacedSnapshot.getBlock(), replacedSnapshot,
                CraftBlock.at(level, clickedPos), held(player, hand), bukkit(player), true, slot(hand));
        event.callEvent();
        return event;
    }

    /** Tells plugins that a player placed several blocks at once. */
    public static BlockMultiPlaceEvent callBlockMultiPlaceEvent(ServerLevel level, Player player,
            InteractionHand hand, List<BlockState> blockStates, BlockPos clickedPos) {
        BlockMultiPlaceEvent event = new BlockMultiPlaceEvent(blockStates, CraftBlock.at(level, clickedPos),
                held(player, hand), bukkit(player), true, slot(hand));
        event.callEvent();
        return event;
    }

    /** Tells plugins that an entity targets a living one. */
    public static EntityTargetLivingEntityEvent callEntityTargetLivingEvent(Entity entity,
            @Nullable LivingEntity target, EntityTargetEvent.TargetReason reason) {
        EntityTargetLivingEntityEvent event = new EntityTargetLivingEntityEvent(LiveEntity.bukkit(entity),
                target == null ? null : (org.bukkit.entity.LivingEntity) LiveEntity.bukkit(target), reason);
        event.callEvent();
        return event;
    }
}
