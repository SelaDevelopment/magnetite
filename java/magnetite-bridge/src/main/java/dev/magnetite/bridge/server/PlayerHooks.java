package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.player.PlayerArmorChangeEvent;
import com.destroystokyo.paper.event.player.PlayerJumpEvent;
import com.destroystokyo.paper.event.player.PlayerSetSpawnEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.event.entity.EntityEquipmentChangedEvent;
import io.papermc.paper.event.player.PlayerStopUsingItemEvent;
import java.util.ArrayList;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import net.kyori.adventure.text.Component;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.event.entity.EntityResurrectEvent;
import org.bukkit.event.player.PlayerShearEntityEvent;
import org.bukkit.event.player.PlayerSpawnChangeEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;
import org.jspecify.annotations.Nullable;

/** Events about what players do with themselves and their items. */
@SuppressWarnings({"deprecation", "removal"})
final class PlayerHooks {

    static final int PLAYER_JUMP = 155;
    static final int EQUIPMENT = 156;
    static final int RESURRECT = 157;
    static final int SHEAR = 158;
    static final int SET_SPAWN = 159;
    static final int STOP_USING = 160;

    private static final EquipmentSlot[] SLOTS = {
        EquipmentSlot.HAND, EquipmentSlot.OFF_HAND, EquipmentSlot.FEET, EquipmentSlot.LEGS,
        EquipmentSlot.CHEST, EquipmentSlot.HEAD, EquipmentSlot.BODY, EquipmentSlot.SADDLE
    };

    private PlayerHooks() {
    }

    static void add() {
        Hooks.on(PLAYER_JUMP, "PLAYER_JUMP", PlayerHooks::jump, PlayerJumpEvent::getHandlerList);
        Hooks.on(EQUIPMENT, "EQUIPMENT", PlayerHooks::equipment,
                PlayerArmorChangeEvent::getHandlerList, EntityEquipmentChangedEvent::getHandlerList);
        Hooks.on(RESURRECT, "RESURRECT", PlayerHooks::resurrect, EntityResurrectEvent::getHandlerList);
        Hooks.on(SHEAR, "SHEAR", PlayerHooks::shear, PlayerShearEntityEvent::getHandlerList);
        Hooks.on(SET_SPAWN, "SET_SPAWN", PlayerHooks::setSpawn,
                PlayerSpawnChangeEvent::getHandlerList, PlayerSetSpawnEvent::getHandlerList);
        Hooks.on(STOP_USING, "STOP_USING", PlayerHooks::stopUsing, PlayerStopUsingItemEvent::getHandlerList);
    }

    /** One changed equipment slot. */
    private record Change(ItemStack oldItem, ItemStack newItem) implements EntityEquipmentChangedEvent.EquipmentChange {
        @Override
        public ItemStack oldItem() {
            return oldItem.clone();
        }

        @Override
        public ItemStack newItem() {
            return newItem.clone();
        }
    }

    // A cancelled jump answers the place to move the player back to.
    private static byte[] jump(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Location from = in.rotated();
        Location to = in.rotated();
        if (player == null) {
            return Hooks.NONE;
        }
        PlayerJumpEvent event = Hooks.call(in, new PlayerJumpEvent(player, from, to));
        Wire.Writer out = EventIn.result(event.isCancelled());
        Location back = event.getFrom();
        EventIn.dbl(EventIn.dbl(EventIn.dbl(out, back.getX()), back.getY()), back.getZ());
        EventIn.dbl(EventIn.dbl(out, back.getYaw()), back.getPitch());
        return out.toBytes();
    }

    // Players get one armor event per changed armor slot before the event about all slots.
    private static byte[] equipment(EventIn in) {
        Entity entity = in.entity();
        Map<EquipmentSlot, EntityEquipmentChangedEvent.EquipmentChange> changes = new EnumMap<>(EquipmentSlot.class);
        for (int left = in.i32(); left > 0; left--) {
            changes.put(SLOTS[in.i32()], new Change(in.item(), in.item()));
        }
        if (!(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        if (living instanceof MagnetitePlayer player) {
            for (var change : changes.entrySet()) {
                var type = armor(change.getKey());
                if (type != null) {
                    Hooks.call(in, new PlayerArmorChangeEvent(player, type,
                            change.getValue().oldItem(), change.getValue().newItem()));
                }
            }
        }
        Hooks.call(in, new EntityEquipmentChangedEvent(living, changes));
        return Hooks.NONE;
    }

    private static PlayerArmorChangeEvent.@Nullable SlotType armor(EquipmentSlot slot) {
        return switch (slot) {
            case HEAD -> PlayerArmorChangeEvent.SlotType.HEAD;
            case CHEST -> PlayerArmorChangeEvent.SlotType.CHEST;
            case LEGS -> PlayerArmorChangeEvent.SlotType.LEGS;
            case FEET -> PlayerArmorChangeEvent.SlotType.FEET;
            default -> null;
        };
    }

    // Starts out cancelled when no hand holds a totem.
    private static byte[] resurrect(EventIn in) {
        Entity entity = in.entity();
        int hand = in.i32();
        if (!(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        EntityResurrectEvent event = new EntityResurrectEvent(living, hand < 0 ? null : SLOTS[hand]);
        event.setCancelled(hand < 0);
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] shear(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity entity = in.entity();
        ItemStack tool = in.item();
        EquipmentSlot hand = SLOTS[in.i32()];
        List<ItemStack> drops = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            drops.add(in.item());
        }
        if (player == null || entity == null) {
            return Hooks.NONE;
        }
        PlayerShearEntityEvent event = Hooks.call(in, new PlayerShearEntityEvent(player, entity, tool, hand, drops));
        Wire.Writer out = EventIn.result(event.isCancelled()).i32(event.getDrops().size());
        for (ItemStack drop : event.getDrops()) {
            out.bytes(ItemCodec.encode(drop));
        }
        return out.toBytes();
    }

    // The older event runs first and the newer one starts with what it left.
    private static byte[] setSpawn(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        String cause = in.text();
        boolean has = in.flag();
        World world = in.server.world(in.i32());
        Location at = in.rotated();
        at.setWorld(world);
        boolean forced = in.flag();
        boolean notify = in.flag();
        if (player == null) {
            return Hooks.NONE;
        }
        String known = cause.equals("PLAYER_RESPAWN") ? "RESET" : cause;
        PlayerSpawnChangeEvent old = Hooks.call(in, new PlayerSpawnChangeEvent(player, has ? at : null, forced,
                EventIn.named(PlayerSpawnChangeEvent.Cause.class, known, PlayerSpawnChangeEvent.Cause.UNKNOWN)));
        PlayerSetSpawnEvent event = new PlayerSetSpawnEvent(player,
                EventIn.named(PlayerSetSpawnEvent.Cause.class, cause, PlayerSetSpawnEvent.Cause.UNKNOWN),
                old.getNewSpawn(), old.isForced(), notify,
                notify ? Component.translatable("block.minecraft.set_spawn") : null);
        event.setCancelled(old.isCancelled());
        Hooks.call(in, event);
        Location to = event.getLocation();
        Component text = event.willNotifyPlayer() ? event.getNotification() : null;
        Wire.Writer out = EventIn.result(event.isCancelled()).i32(to == null ? 0 : 1);
        Location spot = to == null ? at : to;
        out.i32(spot.getWorld() instanceof MagnetiteWorld w ? w.rustId() : 0);
        EventIn.dbl(EventIn.dbl(EventIn.dbl(out, spot.getX()), spot.getY()), spot.getZ());
        EventIn.dbl(EventIn.dbl(out, spot.getYaw()), spot.getPitch()).i32(event.isForced() ? 1 : 0);
        return out.text(text == null ? "" : Text.toJson(text)).toBytes();
    }

    private static byte[] stopUsing(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ItemStack item = in.item();
        int ticks = in.i32();
        if (player != null) {
            Hooks.call(in, new PlayerStopUsingItemEvent(player, item, ticks));
        }
        return Hooks.NONE;
    }
}
