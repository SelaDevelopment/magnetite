package dev.magnetite.bridge.server;

import io.papermc.paper.event.entity.EntityAttemptSmashAttackEvent;
import io.papermc.paper.event.entity.EntityAttemptSpinAttackEvent;
import io.papermc.paper.event.entity.EntityBreakByEntityEvent;
import io.papermc.paper.event.entity.EntityBreakEvent;
import io.papermc.paper.event.entity.EntityCollideWithEntityEvent;
import io.papermc.paper.event.entity.EntityDamageItemEvent;
import io.papermc.paper.event.entity.EntityEffectTickEvent;
import io.papermc.paper.event.entity.EntityLandEvent;
import io.papermc.paper.event.entity.EntityLungeEvent;
import io.papermc.paper.event.entity.EntityMoveEvent;
import io.papermc.paper.event.entity.EntityPotentSulfurLaunchEvent;
import io.papermc.paper.event.entity.EntityToggleSitEvent;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Block;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.entity.ArrowBodyCountChangeEvent;
import org.bukkit.inventory.ItemStack;
import org.bukkit.potion.PotionEffectType;
import org.bukkit.util.Vector;

/** Hook events of what happens to the body of an entity. */
final class BodyHooks {

    static final int BODY_ARROWS = 285;
    static final int LAND = 286;
    static final int EFFECT_TICK = 287;
    static final int ITEM_DAMAGE = 288;
    static final int SIT = 289;
    static final int SMASH = 290;
    static final int SPIN = 291;
    static final int LUNGE = 292;
    static final int COLLIDE = 293;
    static final int GEYSER = 294;
    static final int ENTITY_MOVE = 295;
    static final int ENTITY_BREAK = 296;

    private BodyHooks() {
    }

    static void add() {
        Hooks.on(BODY_ARROWS, "BODY_ARROWS", BodyHooks::arrows, ArrowBodyCountChangeEvent::getHandlerList);
        Hooks.on(LAND, "LAND", BodyHooks::land, EntityLandEvent::getHandlerList);
        Hooks.on(EFFECT_TICK, "EFFECT_TICK", BodyHooks::effect, EntityEffectTickEvent::getHandlerList);
        Hooks.on(ITEM_DAMAGE, "ITEM_DAMAGE", BodyHooks::item, EntityDamageItemEvent::getHandlerList);
        Hooks.on(SIT, "SIT", BodyHooks::sit, EntityToggleSitEvent::getHandlerList);
        Hooks.on(SMASH, "SMASH", BodyHooks::smash, EntityAttemptSmashAttackEvent::getHandlerList);
        Hooks.on(SPIN, "SPIN", BodyHooks::spin, EntityAttemptSpinAttackEvent::getHandlerList);
        Hooks.on(LUNGE, "LUNGE", BodyHooks::lunge, EntityLungeEvent::getHandlerList);
        Hooks.on(COLLIDE, "COLLIDE", BodyHooks::collide, EntityCollideWithEntityEvent::getHandlerList);
        Hooks.on(GEYSER, "GEYSER", BodyHooks::geyser, EntityPotentSulfurLaunchEvent::getHandlerList);
        Hooks.on(ENTITY_MOVE, "ENTITY_MOVE", BodyHooks::move, EntityMoveEvent::getHandlerList);
        Hooks.on(ENTITY_BREAK, "ENTITY_BREAK", BodyHooks::broken, EntityBreakEvent::getHandlerList);
    }

    private static <E extends Event & Cancellable> byte[] ask(EventIn in, E event) {
        return EventIn.result(Hooks.call(in, event).isCancelled()).toBytes();
    }

    // Entity, old and new arrows and whether a reset took them. Result the new arrows.
    private static byte[] arrows(EventIn in) {
        Entity entity = in.entity();
        int old = in.i32();
        int now = in.i32();
        boolean reset = in.flag();
        if (!(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new ArrowBodyCountChangeEvent(living, old, now, reset));
        return EventIn.result(event.isCancelled()).i32(event.getNewAmount()).toBytes();
    }

    // Entity, block and fall distance. Result the fall distance.
    private static byte[] land(EventIn in) {
        Entity entity = in.entity();
        Block block = in.block();
        double fall = in.f64();
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityLandEvent event = Hooks.call(in, new EntityLandEvent(entity, block, fall));
        return EventIn.dbl(EventIn.result(event.isCancelled()), event.getFallDistance()).toBytes();
    }

    // Entity, effect and amplifier.
    private static byte[] effect(EventIn in) {
        Entity entity = in.entity();
        NamespacedKey key = NamespacedKey.fromString(in.text());
        int amplifier = in.i32();
        PotionEffectType type = key == null ? null : Registry.EFFECT.get(key);
        return type != null && entity instanceof LivingEntity living
                ? ask(in, new EntityEffectTickEvent(living, type, amplifier)) : Hooks.NONE;
    }

    // Entity, item and damage. Result the damage.
    private static byte[] item(EventIn in) {
        Entity entity = in.entity();
        ItemStack item = in.item();
        int damage = in.i32();
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityDamageItemEvent event = Hooks.call(in, new EntityDamageItemEvent(entity, item, damage));
        return EventIn.result(event.isCancelled()).i32(event.getDamage()).toBytes();
    }

    // Entity and whether it sits down.
    private static byte[] sit(EventIn in) {
        Entity entity = in.entity();
        boolean sits = in.flag();
        return entity == null ? Hooks.NONE : ask(in, new EntityToggleSitEvent(entity, sits));
    }

    // Attacker, target, weapon and whether it smashes. Result whether it smashes.
    private static byte[] smash(EventIn in) {
        Entity attacker = in.entity();
        Entity target = in.entity();
        ItemStack weapon = in.item();
        boolean smashes = in.flag();
        if (!(attacker instanceof LivingEntity hitter) || !(target instanceof LivingEntity hit)) {
            return Hooks.NONE;
        }
        Event.Result result = Hooks.call(in, new EntityAttemptSmashAttackEvent(hitter, hit, weapon, smashes)).getResult();
        boolean does = result == Event.Result.DEFAULT ? smashes : result == Event.Result.ALLOW;
        return EventIn.result(false).i32(does ? 1 : 0).toBytes();
    }

    // Attacker and target.
    private static byte[] spin(EventIn in) {
        return in.entity() instanceof LivingEntity attacker && in.entity() instanceof LivingEntity target
                ? ask(in, new EntityAttemptSpinAttackEvent(attacker, target)) : Hooks.NONE;
    }

    // Entity and power. Result the power.
    private static byte[] lunge(EventIn in) {
        Entity entity = in.entity();
        int power = in.i32();
        if (!(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        EntityLungeEvent event = Hooks.call(in, new EntityLungeEvent(living, power));
        return EventIn.result(event.isCancelled()).i32(event.getLungePower()).toBytes();
    }

    // The two entities.
    private static byte[] collide(EventIn in) {
        Entity first = in.entity();
        Entity second = in.entity();
        return first == null || second == null ? Hooks.NONE : ask(in, new EntityCollideWithEntityEvent(first, second));
    }

    // Entity, sulfur block, top of the water and added speed.
    private static byte[] geyser(EventIn in) {
        Entity entity = in.entity();
        Block sulfur = in.block();
        Location source = in.location();
        double[] add = in.vec();
        if (entity != null) {
            Hooks.call(in, new EntityPotentSulfurLaunchEvent(entity, sulfur, source, new Vector(add[0], add[1], add[2])));
        }
        return Hooks.NONE;
    }

    // Entity, old place and new place. Result whether the new place changed and the new place.
    private static byte[] move(EventIn in) {
        Entity entity = in.entity();
        Location from = in.rotated();
        Location to = in.rotated();
        if (!(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        EntityMoveEvent event = Hooks.call(in, new EntityMoveEvent(living, from, to.clone()));
        Location now = event.getTo();
        boolean changed = !event.isCancelled() && !now.equals(to);
        if (changed && now.getWorld() != null && !now.getWorld().equals(to.getWorld())) {
            living.teleport(now);
            changed = false;
        }
        var out = EventIn.result(event.isCancelled()).i32(changed ? 1 : 0);
        for (double v : new double[] {now.getX(), now.getY(), now.getZ(), now.getYaw(), now.getPitch()}) {
            EventIn.dbl(out, v);
        }
        return out.toBytes();
    }

    // Entity, cause, remover, damage type and whether plugins kept it already.
    private static byte[] broken(EventIn in) {
        Entity entity = in.entity();
        var cause = EventIn.named(EntityBreakEvent.RemoveCause.class, in.text(), EntityBreakEvent.RemoveCause.DEFAULT);
        Entity remover = in.entity();
        String type = in.text();
        boolean kept = in.flag();
        if (entity == null) {
            return Hooks.NONE;
        }
        var event = remover == null ? new EntityBreakEvent(entity, cause)
                : new EntityBreakByEntityEvent(entity, remover,
                        WorldHookEvents.source(type, remover, remover.getLocation()), cause);
        event.setCancelled(kept);
        return ask(in, event);
    }
}
