package dev.magnetite.bridge.server;

import dev.magnetite.bridge.Wire;
import io.papermc.paper.event.entity.ElderGuardianAppearanceEvent;
import io.papermc.paper.event.entity.PufferFishStateChangeEvent;
import io.papermc.paper.event.entity.ShulkerDuplicateEvent;
import io.papermc.paper.event.entity.TameableDeathMessageEvent;
import io.papermc.paper.event.entity.WaterBottleSplashEvent;
import io.papermc.paper.event.player.PlayerNameEntityEvent;
import io.papermc.paper.event.player.PlayerToggleEntityAgeLockEvent;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import net.kyori.adventure.text.Component;
import org.bukkit.entity.AbstractHorse;
import org.bukkit.entity.Bat;
import org.bukkit.entity.ElderGuardian;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Mob;
import org.bukkit.entity.Player;
import org.bukkit.entity.PufferFish;
import org.bukkit.entity.Shulker;
import org.bukkit.entity.Strider;
import org.bukkit.entity.Tameable;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.entity.BatToggleSleepEvent;
import org.bukkit.event.entity.HorseJumpEvent;
import org.bukkit.event.entity.StriderTemperatureChangeEvent;
import org.bukkit.inventory.EquipmentSlot;
import org.bukkit.inventory.ItemStack;

/** Hook events of animals and of what players do to them. */
final class AnimalHooks {

    static final int NAME_ENTITY = 275;
    static final int HORSE_JUMP = 276;
    static final int AGE_LOCK = 277;
    static final int BAT_SLEEP = 278;
    static final int PUFF = 279;
    static final int SHULKER_DUPLICATE = 280;
    static final int ELDER_CURSE = 281;
    static final int STRIDER_COLD = 282;
    static final int PET_DEATH = 283;
    static final int WATER_SPLASH = 284;

    private AnimalHooks() {
    }

    static void add() {
        Hooks.on(NAME_ENTITY, "NAME_ENTITY", AnimalHooks::name, PlayerNameEntityEvent::getHandlerList);
        Hooks.on(HORSE_JUMP, "HORSE_JUMP", AnimalHooks::jump, HorseJumpEvent::getHandlerList);
        Hooks.on(AGE_LOCK, "AGE_LOCK", AnimalHooks::ageLock, PlayerToggleEntityAgeLockEvent::getHandlerList);
        Hooks.on(BAT_SLEEP, "BAT_SLEEP", AnimalHooks::bat, BatToggleSleepEvent::getHandlerList);
        Hooks.on(PUFF, "PUFF", AnimalHooks::puff, PufferFishStateChangeEvent::getHandlerList);
        Hooks.on(SHULKER_DUPLICATE, "SHULKER_DUPLICATE", AnimalHooks::shulker, ShulkerDuplicateEvent::getHandlerList);
        Hooks.on(ELDER_CURSE, "ELDER_CURSE", AnimalHooks::curse, ElderGuardianAppearanceEvent::getHandlerList);
        Hooks.on(STRIDER_COLD, "STRIDER_COLD", AnimalHooks::strider, StriderTemperatureChangeEvent::getHandlerList);
        Hooks.on(PET_DEATH, "PET_DEATH", AnimalHooks::petDeath, TameableDeathMessageEvent::getHandlerList);
        Hooks.on(WATER_SPLASH, "WATER_SPLASH", AnimalHooks::water, WaterBottleSplashEvent::getHandlerList);
    }

    private static <E extends Event & Cancellable> byte[] ask(EventIn in, E event) {
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    // Player, entity and name. Result whether another entity got the name, the name and whether the mob stays.
    private static byte[] name(EventIn in) {
        Player player = in.player(in.i32());
        Entity entity = in.entity();
        Component name = Text.fromJson(in.text());
        if (player == null || !(entity instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        PlayerNameEntityEvent event = Hooks.call(in, new PlayerNameEntityEvent(player, living, name, true));
        boolean other = !event.isCancelled() && event.getEntity().getEntityId() != living.getEntityId();
        Component given = event.getName();
        if (other) {
            event.getEntity().customName(given);
            if (event.isPersistent() && event.getEntity() instanceof Mob mob) {
                mob.setPersistenceRequired(true);
            }
        }
        return EventIn.result(event.isCancelled()).i32(other ? 1 : 0)
                .text(given == null ? "" : Text.toJson(given)).i32(event.isPersistent() ? 1 : 0).toBytes();
    }

    // Horse and power.
    private static byte[] jump(EventIn in) {
        Entity entity = in.entity();
        float power = (float) in.f64();
        return entity instanceof AbstractHorse horse ? ask(in, new HorseJumpEvent(horse, power)) : Hooks.NONE;
    }

    // Player, baby, dandelion and whether the age locks.
    private static byte[] ageLock(EventIn in) {
        Player player = in.player(in.i32());
        Entity entity = in.entity();
        ItemStack item = in.item();
        boolean locks = in.flag();
        return player != null && entity instanceof LivingEntity living
                ? ask(in, new PlayerToggleEntityAgeLockEvent(player, living, item, EquipmentSlot.HAND, locks))
                : Hooks.NONE;
    }

    // Bat and whether it wakes.
    private static byte[] bat(EventIn in) {
        Entity entity = in.entity();
        boolean awake = in.flag();
        return entity instanceof Bat bat ? ask(in, new BatToggleSleepEvent(bat, awake)) : Hooks.NONE;
    }

    // Puffer fish and new state.
    private static byte[] puff(EventIn in) {
        Entity entity = in.entity();
        int state = in.i32();
        return entity instanceof PufferFish fish ? ask(in, new PufferFishStateChangeEvent(fish, state)) : Hooks.NONE;
    }

    // Parent and new shulker.
    private static byte[] shulker(EventIn in) {
        Entity parent = in.entity();
        Entity child = in.entity();
        return parent instanceof Shulker old && child instanceof Shulker young
                ? ask(in, new ShulkerDuplicateEvent(young, old)) : Hooks.NONE;
    }

    // Elder guardian and player.
    private static byte[] curse(EventIn in) {
        Entity entity = in.entity();
        Player player = in.player(in.i32());
        return player != null && entity instanceof ElderGuardian elder
                ? ask(in, new ElderGuardianAppearanceEvent(elder, player)) : Hooks.NONE;
    }

    // Strider and whether it shivers.
    private static byte[] strider(EventIn in) {
        Entity entity = in.entity();
        boolean cold = in.flag();
        return entity instanceof Strider strider ? ask(in, new StriderTemperatureChangeEvent(strider, cold)) : Hooks.NONE;
    }

    // Pet and message. Result the message.
    private static byte[] petDeath(EventIn in) {
        Entity entity = in.entity();
        Component message = Text.fromJson(in.text());
        if (!(entity instanceof Tameable pet)) {
            return Hooks.NONE;
        }
        TameableDeathMessageEvent event = Hooks.call(in, new TameableDeathMessageEvent(pet, message));
        return EventIn.result(event.isCancelled()).text(Text.toJson(event.deathMessage())).toBytes();
    }

    private static Set<LivingEntity> living(EventIn in) {
        Set<LivingEntity> out = new HashSet<>();
        for (int left = in.i32(); left > 0; left--) {
            if (in.entity() instanceof LivingEntity entity) {
                out.add(entity);
            }
        }
        return out;
    }

    // Bottle with its hit and the entities it hurts, wets and puts out. Result the same three lists.
    private static byte[] water(EventIn in) {
        EntityHookEvents.Broken broken = EntityHookEvents.broken(in);
        Map<LivingEntity, Double> hurt = new HashMap<>();
        living(in).forEach(entity -> hurt.put(entity, 1.0));
        Set<LivingEntity> wet = living(in);
        Set<LivingEntity> out = living(in);
        if (broken == null) {
            return Hooks.NONE;
        }
        WaterBottleSplashEvent event = Hooks.call(in, new WaterBottleSplashEvent(broken.potion(), broken.hit(),
                broken.block(), broken.face(), hurt, wet, out));
        Wire.Writer w = EventIn.result(event.isCancelled());
        for (Collection<LivingEntity> list : List.of(event.getToDamage(), event.getToRehydrate(),
                event.getToExtinguish())) {
            w.i32(list.size());
            list.forEach(entity -> w.i32(entity.getEntityId()));
        }
        return w.toBytes();
    }
}
