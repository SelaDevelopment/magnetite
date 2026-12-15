package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.player.PlayerAttackEntityCooldownResetEvent;
import com.destroystokyo.paper.event.player.PlayerElytraBoostEvent;
import com.destroystokyo.paper.event.player.PlayerLaunchProjectileEvent;
import com.destroystokyo.paper.event.player.PlayerReadyArrowEvent;
import com.destroystokyo.paper.event.player.PlayerStartSpectatingEntityEvent;
import com.destroystokyo.paper.event.player.PlayerStopSpectatingEntityEvent;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import io.papermc.paper.event.entity.EntityLoadCrossbowEvent;
import io.papermc.paper.event.packet.PlayerChunkLoadEvent;
import io.papermc.paper.event.packet.PlayerChunkUnloadEvent;
import io.papermc.paper.event.player.PlayerDeepSleepEvent;
import io.papermc.paper.event.player.PlayerShieldDisableEvent;
import io.papermc.paper.event.player.PlayerSwapWithEquipmentSlotEvent;
import io.papermc.paper.event.player.PlayerTrackEntityEvent;
import io.papermc.paper.event.player.PlayerUntrackEntityEvent;
import java.util.Locale;
import org.bukkit.Chunk;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Firework;
import org.bukkit.entity.Item;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Projectile;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.entity.EntityExhaustionEvent;
import org.bukkit.event.entity.EntityExhaustionEvent.ExhaustionReason;
import org.bukkit.event.player.PlayerPickupArrowEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;

/** Hook events about what players see and what they do with items. */
@SuppressWarnings({"deprecation", "removal"})
final class DeedHooks {

    static final int PLAYER_CHUNK = 253;
    static final int PLAYER_TRACK = 254;
    static final int PLAYER_UNTRACK = 255;
    static final int EXHAUSTION = 256;
    static final int READY_ARROW = 257;
    static final int LOAD_CROSSBOW = 258;
    static final int PLAYER_LAUNCH = 259;
    static final int ELYTRA_BOOST = 260;
    static final int PICKUP_ARROW = 261;
    static final int SPECTATE = 262;
    static final int COOLDOWN_RESET = 263;
    static final int SHIELD_DISABLE = 264;
    static final int EQUIPMENT_SWAP = 265;
    static final int DEEP_SLEEP = 266;

    private DeedHooks() {
    }

    static void add() {
        Hooks.on(PLAYER_CHUNK, "PLAYER_CHUNK", DeedHooks::chunk, PlayerChunkLoadEvent::getHandlerList,
                PlayerChunkUnloadEvent::getHandlerList);
        Hooks.on(PLAYER_TRACK, "PLAYER_TRACK", DeedHooks::track, PlayerTrackEntityEvent::getHandlerList);
        Hooks.on(PLAYER_UNTRACK, "PLAYER_UNTRACK", DeedHooks::untrack, PlayerUntrackEntityEvent::getHandlerList);
        Hooks.on(EXHAUSTION, "EXHAUSTION", DeedHooks::exhaustion, EntityExhaustionEvent::getHandlerList);
        Hooks.on(READY_ARROW, "READY_ARROW", DeedHooks::readyArrow, PlayerReadyArrowEvent::getHandlerList);
        Hooks.on(LOAD_CROSSBOW, "LOAD_CROSSBOW", DeedHooks::loadCrossbow, EntityLoadCrossbowEvent::getHandlerList);
        Hooks.on(PLAYER_LAUNCH, "PLAYER_LAUNCH", DeedHooks::launch, PlayerLaunchProjectileEvent::getHandlerList);
        Hooks.on(ELYTRA_BOOST, "ELYTRA_BOOST", DeedHooks::boost, PlayerElytraBoostEvent::getHandlerList);
        Hooks.on(PICKUP_ARROW, "PICKUP_ARROW", DeedHooks::pickupArrow, PlayerPickupArrowEvent::getHandlerList);
        Hooks.on(SPECTATE, "SPECTATE", DeedHooks::spectate, PlayerStartSpectatingEntityEvent::getHandlerList,
                PlayerStopSpectatingEntityEvent::getHandlerList);
        Hooks.on(COOLDOWN_RESET, "COOLDOWN_RESET", DeedHooks::cooldownReset,
                PlayerAttackEntityCooldownResetEvent::getHandlerList);
        Hooks.on(SHIELD_DISABLE, "SHIELD_DISABLE", DeedHooks::shieldDisable,
                PlayerShieldDisableEvent::getHandlerList);
        Hooks.on(EQUIPMENT_SWAP, "EQUIPMENT_SWAP", DeedHooks::equipmentSwap,
                PlayerSwapWithEquipmentSlotEvent::getHandlerList);
        Hooks.on(DEEP_SLEEP, "DEEP_SLEEP", DeedHooks::deepSleep, PlayerDeepSleepEvent::getHandlerList);
    }

    private static <E extends Event & Cancellable> byte[] ask(EventIn in, E event) {
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] chunk(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Chunk chunk = in.world.getChunkAt(in.i32(), in.i32());
        if (player != null) {
            Hooks.call(in, in.flag() ? new PlayerChunkLoadEvent(chunk, player)
                    : new PlayerChunkUnloadEvent(chunk, player));
        }
        return Hooks.NONE;
    }

    private static byte[] track(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity entity = in.entity();
        return player == null || entity == null ? Hooks.NONE
                : ask(in, new PlayerTrackEntityEvent(player, entity));
    }

    private static byte[] untrack(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity entity = in.entity();
        if (player != null && entity != null) {
            Hooks.call(in, new PlayerUntrackEntityEvent(player, entity));
        }
        return Hooks.NONE;
    }

    // Answers how much the player gets exhausted.
    private static byte[] exhaustion(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ExhaustionReason reason = EventIn.named(ExhaustionReason.class, in.text(), ExhaustionReason.UNKNOWN);
        float amount = (float) in.f64();
        if (player == null) {
            return Hooks.NONE;
        }
        EntityExhaustionEvent event = Hooks.call(in, new EntityExhaustionEvent(player, reason, amount));
        return EventIn.dbl(EventIn.result(event.isCancelled()), event.getExhaustion()).toBytes();
    }

    private static byte[] readyArrow(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ItemStack bow = in.item();
        return player == null ? Hooks.NONE : ask(in, new PlayerReadyArrowEvent(player, bow, in.item()));
    }

    // Answers whether the ammo is used up.
    private static byte[] loadCrossbow(EventIn in) {
        Entity entity = in.entity();
        ItemStack crossbow = in.item();
        EquipmentSlot hand = hand(in.i32());
        if (!(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        EntityLoadCrossbowEvent event = Hooks.call(in, new EntityLoadCrossbowEvent(living, crossbow, hand));
        return consumed(event.isCancelled(), event.shouldConsumeItem());
    }

    // Answers whether the thrown item is used up.
    private static byte[] launch(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ItemStack item = in.item();
        if (player == null || !(in.entity() instanceof Projectile projectile)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerLaunchProjectileEvent(player, item, projectile));
        return consumed(event.isCancelled(), event.shouldConsume());
    }

    // Answers whether the rocket is used up.
    private static byte[] boost(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ItemStack item = in.item();
        EquipmentSlot hand = hand(in.i32());
        if (player == null || !(in.entity() instanceof Firework firework)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerElytraBoostEvent(player, item, firework, hand));
        return consumed(event.isCancelled(), event.shouldConsume());
    }

    private static byte[] pickupArrow(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity item = in.entity();
        Entity arrow = in.entity();
        if (player == null || !(item instanceof Item stack) || !(arrow instanceof AbstractArrow shot)) {
            return Hooks.NONE;
        }
        return ask(in, new PlayerPickupArrowEvent(player, stack, shot));
    }

    private static byte[] spectate(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity old = in.byId(in.i32());
        Entity target = in.byId(in.i32());
        if (player == null) {
            return Hooks.NONE;
        }
        if (old == null) {
            old = player;
        }
        return target == null ? ask(in, new PlayerStopSpectatingEntityEvent(player, old))
                : ask(in, new PlayerStartSpectatingEntityEvent(player, old, target));
    }

    private static byte[] cooldownReset(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity victim = in.entity();
        float strength = (float) in.f64();
        return player == null || victim == null ? Hooks.NONE
                : ask(in, new PlayerAttackEntityCooldownResetEvent(player, victim, strength));
    }

    // Answers the ticks the shield stays down.
    private static byte[] shieldDisable(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        Entity attacker = in.byId(in.i32());
        int ticks = in.i32();
        if (player == null || attacker == null) {
            return Hooks.NONE;
        }
        PlayerShieldDisableEvent event = Hooks.call(in, new PlayerShieldDisableEvent(player, attacker, ticks));
        return EventIn.result(event.isCancelled()).i32(event.getCooldown()).toBytes();
    }

    private static byte[] equipmentSwap(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        ItemStack held = in.item();
        EquipmentSlot slot = EventIn.named(EquipmentSlot.class, in.text().toUpperCase(Locale.ROOT),
                EquipmentSlot.CHEST);
        return player == null ? Hooks.NONE
                : ask(in, new PlayerSwapWithEquipmentSlotEvent(player, held, slot, in.item()));
    }

    private static byte[] deepSleep(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        return player == null ? Hooks.NONE : ask(in, new PlayerDeepSleepEvent(player));
    }

    private static byte[] consumed(boolean cancelled, boolean consume) {
        return EventIn.result(cancelled).i32(consume ? 1 : 0).toBytes();
    }

    private static EquipmentSlot hand(int hand) {
        return hand == 0 ? EquipmentSlot.HAND : EquipmentSlot.OFF_HAND;
    }
}
