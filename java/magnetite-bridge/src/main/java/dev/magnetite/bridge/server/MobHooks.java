package dev.magnetite.bridge.server;

import com.destroystokyo.paper.event.entity.CreeperIgniteEvent;
import com.destroystokyo.paper.event.entity.EnderDragonFireballHitEvent;
import com.destroystokyo.paper.event.entity.EnderDragonFlameEvent;
import com.destroystokyo.paper.event.entity.EnderDragonShootFireballEvent;
import com.destroystokyo.paper.event.entity.EndermanAttackPlayerEvent;
import com.destroystokyo.paper.event.entity.EndermanEscapeEvent;
import com.destroystokyo.paper.event.entity.EntityJumpEvent;
import com.destroystokyo.paper.event.entity.EntityPathfindEvent;
import com.destroystokyo.paper.event.entity.EntityZapEvent;
import com.destroystokyo.paper.event.entity.ExperienceOrbMergeEvent;
import com.destroystokyo.paper.event.entity.PhantomPreSpawnEvent;
import com.destroystokyo.paper.event.entity.PlayerNaturallySpawnCreaturesEvent;
import com.destroystokyo.paper.event.entity.PreCreatureSpawnEvent;
import com.destroystokyo.paper.event.entity.SkeletonHorseTrapEvent;
import com.destroystokyo.paper.event.entity.SlimeChangeDirectionEvent;
import com.destroystokyo.paper.event.entity.SlimePathfindEvent;
import com.destroystokyo.paper.event.entity.SlimeSwimEvent;
import com.destroystokyo.paper.event.entity.SlimeTargetLivingEntityEvent;
import com.destroystokyo.paper.event.entity.SlimeWanderEvent;
import com.destroystokyo.paper.event.entity.ThrownEggHatchEvent;
import com.destroystokyo.paper.event.entity.TurtleGoHomeEvent;
import com.destroystokyo.paper.event.entity.TurtleLayEggEvent;
import com.destroystokyo.paper.event.entity.TurtleStartDiggingEvent;
import com.destroystokyo.paper.event.entity.WitchConsumePotionEvent;
import com.destroystokyo.paper.event.entity.WitchReadyPotionEvent;
import com.destroystokyo.paper.event.entity.WitchThrowPotionEvent;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.inventory.ItemCodec;
import io.papermc.paper.event.entity.EntityIgniteEvent;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Location;
import org.bukkit.NamespacedKey;
import org.bukkit.Registry;
import org.bukkit.block.Block;
import org.bukkit.block.BlockFace;
import org.bukkit.entity.AbstractCubeMob;
import org.bukkit.entity.Animals;
import org.bukkit.entity.AreaEffectCloud;
import org.bukkit.entity.Creeper;
import org.bukkit.entity.DragonFireball;
import org.bukkit.entity.Egg;
import org.bukkit.entity.EnderDragon;
import org.bukkit.entity.Enderman;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.ExperienceOrb;
import org.bukkit.entity.Firework;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.LightningStrike;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Pig;
import org.bukkit.entity.PigZombie;
import org.bukkit.entity.Sheep;
import org.bukkit.entity.SkeletonHorse;
import org.bukkit.entity.Spellcaster;
import org.bukkit.entity.ThrownExpBottle;
import org.bukkit.entity.Turtle;
import org.bukkit.entity.Villager;
import org.bukkit.entity.Witch;
import org.bukkit.event.Cancellable;
import org.bukkit.event.Event;
import org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason;
import org.bukkit.event.entity.CreeperPowerEvent;
import org.bukkit.event.entity.EnderDragonChangePhaseEvent;
import org.bukkit.event.entity.EntityEnterBlockEvent;
import org.bukkit.event.entity.EntityEnterLoveModeEvent;
import org.bukkit.event.entity.EntitySpellCastEvent;
import org.bukkit.event.entity.ExpBottleEvent;
import org.bukkit.event.entity.FireworkExplodeEvent;
import org.bukkit.event.entity.PigZapEvent;
import org.bukkit.event.entity.PigZombieAngerEvent;
import org.bukkit.event.entity.SheepRegrowWoolEvent;
import org.bukkit.event.entity.VillagerCareerChangeEvent;
import org.bukkit.event.player.PlayerEggThrowEvent;
import org.bukkit.inventory.ItemStack;

/** Events about what mobs and thrown things do. */
@SuppressWarnings({"deprecation", "removal"})
final class MobHooks {

    static final int ENTITY_JUMP = 226;
    static final int PATHFIND = 227;
    static final int CUBE_MOVE = 228;
    static final int TURTLE = 229;
    static final int WITCH_POTION = 230;
    static final int DRAGON_PHASE = 231;
    static final int DRAGON_BREATH = 232;
    static final int DRAGON_FIREBALL = 233;
    static final int CREEPER_POWER = 234;
    static final int CREEPER_IGNITE = 235;
    static final int ENDERMAN_ESCAPE = 236;
    static final int ENDERMAN_ATTACK = 237;
    static final int ENTER_BLOCK = 238;
    static final int LOVE_MODE = 239;
    static final int SPELL_CAST = 240;
    static final int EXP_BOTTLE = 241;
    static final int FIREWORK_EXPLODE = 242;
    static final int ZAP = 243;
    static final int PIGLIN_ANGER = 244;
    static final int WOOL_REGROW = 245;
    static final int CAREER = 246;
    static final int EGG_HATCH = 247;
    static final int ORB_MERGE = 248;
    static final int HORSE_TRAP = 249;
    static final int ENTITY_IGNITE = 250;
    static final int PRE_SPAWN = 251;
    static final int NATURAL_SPAWNS = 252;

    // The flag that skips the rest of a group.
    private static final int ABORT = 2;

    private MobHooks() {
    }

    static void add() {
        Hooks.on(ENTITY_JUMP, "ENTITY_JUMP", MobHooks::jump, EntityJumpEvent::getHandlerList);
        Hooks.on(PATHFIND, "PATHFIND", MobHooks::pathfind, EntityPathfindEvent::getHandlerList);
        Hooks.on(CUBE_MOVE, "CUBE_MOVE", MobHooks::cubeMove, SlimePathfindEvent::getHandlerList);
        Hooks.on(TURTLE, "TURTLE", MobHooks::turtle, TurtleGoHomeEvent::getHandlerList,
                TurtleStartDiggingEvent::getHandlerList, TurtleLayEggEvent::getHandlerList);
        Hooks.on(WITCH_POTION, "WITCH_POTION", MobHooks::witch, WitchConsumePotionEvent::getHandlerList,
                WitchReadyPotionEvent::getHandlerList, WitchThrowPotionEvent::getHandlerList);
        Hooks.on(DRAGON_PHASE, "DRAGON_PHASE", MobHooks::dragonPhase, EnderDragonChangePhaseEvent::getHandlerList);
        Hooks.on(DRAGON_BREATH, "DRAGON_BREATH", MobHooks::dragonBreath,
                EnderDragonShootFireballEvent::getHandlerList, EnderDragonFlameEvent::getHandlerList);
        Hooks.on(DRAGON_FIREBALL, "DRAGON_FIREBALL", MobHooks::dragonFireball,
                EnderDragonFireballHitEvent::getHandlerList);
        Hooks.on(CREEPER_POWER, "CREEPER_POWER", MobHooks::creeperPower, CreeperPowerEvent::getHandlerList);
        Hooks.on(CREEPER_IGNITE, "CREEPER_IGNITE", MobHooks::creeperIgnite, EntityIgniteEvent::getHandlerList);
        Hooks.on(ENDERMAN_ESCAPE, "ENDERMAN_ESCAPE", MobHooks::endermanEscape, EndermanEscapeEvent::getHandlerList);
        Hooks.on(ENDERMAN_ATTACK, "ENDERMAN_ATTACK", MobHooks::endermanAttack,
                EndermanAttackPlayerEvent::getHandlerList);
        Hooks.on(ENTER_BLOCK, "ENTER_BLOCK", MobHooks::enterBlock, EntityEnterBlockEvent::getHandlerList);
        Hooks.on(LOVE_MODE, "LOVE_MODE", MobHooks::loveMode, EntityEnterLoveModeEvent::getHandlerList);
        Hooks.on(SPELL_CAST, "SPELL_CAST", MobHooks::spell, EntitySpellCastEvent::getHandlerList);
        Hooks.on(EXP_BOTTLE, "EXP_BOTTLE", MobHooks::expBottle, ExpBottleEvent::getHandlerList);
        Hooks.on(FIREWORK_EXPLODE, "FIREWORK_EXPLODE", MobHooks::firework, FireworkExplodeEvent::getHandlerList);
        Hooks.on(ZAP, "ZAP", MobHooks::zap, EntityZapEvent::getHandlerList);
        Hooks.on(PIGLIN_ANGER, "PIGLIN_ANGER", MobHooks::piglinAnger, PigZombieAngerEvent::getHandlerList);
        Hooks.on(WOOL_REGROW, "WOOL_REGROW", MobHooks::regrowWool, SheepRegrowWoolEvent::getHandlerList);
        Hooks.on(CAREER, "CAREER", MobHooks::career, VillagerCareerChangeEvent::getHandlerList);
        Hooks.on(EGG_HATCH, "EGG_HATCH", MobHooks::eggHatch, PlayerEggThrowEvent::getHandlerList,
                ThrownEggHatchEvent::getHandlerList);
        Hooks.on(ORB_MERGE, "ORB_MERGE", MobHooks::orbMerge, ExperienceOrbMergeEvent::getHandlerList);
        Hooks.on(HORSE_TRAP, "HORSE_TRAP", MobHooks::horseTrap, SkeletonHorseTrapEvent::getHandlerList);
        Hooks.on(ENTITY_IGNITE, "ENTITY_IGNITE", MobHooks::ignite, EntityIgniteEvent::getHandlerList);
        Hooks.on(PRE_SPAWN, "PRE_SPAWN", MobHooks::preSpawn, PreCreatureSpawnEvent::getHandlerList);
        Hooks.on(NATURAL_SPAWNS, "NATURAL_SPAWNS", MobHooks::naturalSpawns,
                PlayerNaturallySpawnCreaturesEvent::getHandlerList);
    }

    // Calls an event and answers only whether it was cancelled.
    private static <E extends Event & Cancellable> byte[] ask(EventIn in, E event) {
        Hooks.call(in, event);
        return EventIn.result(event.isCancelled()).toBytes();
    }

    private static byte[] jump(EventIn in) {
        return in.entity() instanceof LivingEntity mob ? ask(in, new EntityJumpEvent(mob)) : Hooks.NONE;
    }

    private static byte[] pathfind(EventIn in) {
        Entity mob = in.entity();
        Location to = in.location();
        Entity target = in.byId(in.i32());
        return mob != null ? ask(in, new EntityPathfindEvent(mob, to, target)) : Hooks.NONE;
    }

    // Answers the direction a cube turns to.
    private static byte[] cubeMove(EventIn in) {
        Entity entity = in.entity();
        int what = in.i32();
        float yaw = (float) in.f64();
        Entity target = in.byId(in.i32());
        if (!(entity instanceof AbstractCubeMob cube)) {
            return Hooks.NONE;
        }
        SlimePathfindEvent event;
        if (what == 0) {
            event = new SlimeWanderEvent(cube);
        } else if (what == 1) {
            event = new SlimeSwimEvent(cube);
        } else if (what == 2) {
            event = new SlimeChangeDirectionEvent(cube, yaw);
        } else if (target instanceof LivingEntity living) {
            event = new SlimeTargetLivingEntityEvent(cube, living);
        } else {
            return Hooks.NONE;
        }
        Hooks.call(in, event);
        float turned = event instanceof SlimeChangeDirectionEvent turn ? turn.getNewYaw() : yaw;
        return EventIn.dbl(EventIn.result(event.isCancelled()), turned).toBytes();
    }

    // Answers the number of eggs.
    private static byte[] turtle(EventIn in) {
        Entity entity = in.entity();
        int what = in.i32();
        Location at = in.block().getLocation();
        int eggs = in.i32();
        if (!(entity instanceof Turtle turtle)) {
            return Hooks.NONE;
        }
        if (what == 0) {
            return ask(in, new TurtleGoHomeEvent(turtle));
        }
        if (what == 1) {
            return ask(in, new TurtleStartDiggingEvent(turtle, at));
        }
        TurtleLayEggEvent event = Hooks.call(in, new TurtleLayEggEvent(turtle, at, eggs));
        return EventIn.result(event.isCancelled()).i32(event.getEggCount()).toBytes();
    }

    // Answers the potion to use.
    private static byte[] witch(EventIn in) {
        Entity entity = in.entity();
        int what = in.i32();
        Entity target = in.byId(in.i32());
        ItemStack potion = in.item();
        if (!(entity instanceof Witch witch)) {
            return Hooks.NONE;
        }
        if (what == 0) {
            WitchConsumePotionEvent event = Hooks.call(in, new WitchConsumePotionEvent(witch, potion));
            return potion(event.isCancelled(), event.getPotion());
        }
        if (what == 1) {
            WitchReadyPotionEvent event = Hooks.call(in, new WitchReadyPotionEvent(witch, potion));
            return potion(event.isCancelled(), event.getPotion());
        }
        if (!(target instanceof LivingEntity living)) {
            return Hooks.NONE;
        }
        WitchThrowPotionEvent event = Hooks.call(in, new WitchThrowPotionEvent(witch, living, potion));
        return potion(event.isCancelled(), event.getPotion());
    }

    private static byte[] potion(boolean cancelled, ItemStack potion) {
        boolean none = cancelled || potion == null || potion.isEmpty();
        Wire.Writer out = EventIn.result(none);
        return none ? out.toBytes() : out.bytes(ItemCodec.encode(potion)).toBytes();
    }

    // Answers the new phase.
    private static byte[] dragonPhase(EventIn in) {
        Entity entity = in.entity();
        EnderDragon.Phase[] phases = EnderDragon.Phase.values();
        int from = in.i32();
        // A new dragon comes from no phase.
        EnderDragon.Phase old = from < 0 ? null : phases[from];
        EnderDragon.Phase next = phases[in.i32()];
        if (!(entity instanceof EnderDragon dragon)) {
            return Hooks.NONE;
        }
        EnderDragonChangePhaseEvent event = Hooks.call(in, new EnderDragonChangePhaseEvent(dragon, old, next));
        return EventIn.result(event.isCancelled()).i32(event.getNewPhase().ordinal()).toBytes();
    }

    private static byte[] dragonBreath(EventIn in) {
        Entity entity = in.entity();
        Entity breath = in.entity();
        if (!(entity instanceof EnderDragon dragon)) {
            return Hooks.NONE;
        }
        if (breath instanceof DragonFireball ball) {
            return ask(in, new EnderDragonShootFireballEvent(dragon, ball));
        }
        return breath instanceof AreaEffectCloud cloud ? ask(in, new EnderDragonFlameEvent(dragon, cloud))
                : Hooks.NONE;
    }

    private static byte[] dragonFireball(EventIn in) {
        Entity entity = in.entity();
        Entity breath = in.entity();
        List<LivingEntity> targets = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            if (in.byId(in.i32()) instanceof LivingEntity living) {
                targets.add(living);
            }
        }
        return entity instanceof DragonFireball ball && breath instanceof AreaEffectCloud cloud
                ? ask(in, new EnderDragonFireballHitEvent(ball, targets, cloud)) : Hooks.NONE;
    }

    private static byte[] creeperPower(EventIn in) {
        Entity entity = in.entity();
        Entity bolt = in.byId(in.i32());
        if (!(entity instanceof Creeper creeper)) {
            return Hooks.NONE;
        }
        return ask(in, bolt instanceof LightningStrike strike
                ? new CreeperPowerEvent(creeper, strike, CreeperPowerEvent.PowerCause.LIGHTNING)
                : new CreeperPowerEvent(creeper, CreeperPowerEvent.PowerCause.LIGHTNING));
    }

    // Answers whether the creeper is lit.
    private static byte[] creeperIgnite(EventIn in) {
        if (!(in.entity() instanceof Creeper creeper)) {
            return Hooks.NONE;
        }
        CreeperIgniteEvent event = Hooks.call(in, new CreeperIgniteEvent(creeper, true));
        return EventIn.result(event.isCancelled()).i32(event.isIgnited() ? 1 : 0).toBytes();
    }

    // Answers the ticks the fuse burns.
    private static byte[] ignite(EventIn in) {
        Entity entity = in.entity();
        int fuse = in.i32();
        if (entity == null) {
            return Hooks.NONE;
        }
        EntityIgniteEvent event = Hooks.call(in, new EntityIgniteEvent(entity, fuse));
        return EventIn.result(event.isCancelled()).i32(event.getFuseTime()).toBytes();
    }

    private static byte[] endermanEscape(EventIn in) {
        Entity entity = in.entity();
        var why = EventIn.named(EndermanEscapeEvent.Reason.class, in.text(), EndermanEscapeEvent.Reason.RUNAWAY);
        return entity instanceof Enderman enderman ? ask(in, new EndermanEscapeEvent(enderman, why)) : Hooks.NONE;
    }

    // The event starts cancelled when the player does not stare.
    private static byte[] endermanAttack(EventIn in) {
        Entity entity = in.entity();
        MagnetitePlayer player = in.player(in.i32());
        boolean stares = in.flag();
        if (!(entity instanceof Enderman enderman) || player == null) {
            return Hooks.NONE;
        }
        EndermanAttackPlayerEvent event = new EndermanAttackPlayerEvent(enderman, player);
        event.setCancelled(!stares);
        return ask(in, event);
    }

    private static byte[] enterBlock(EventIn in) {
        Entity entity = in.entity();
        Block block = in.block();
        return entity != null ? ask(in, new EntityEnterBlockEvent(entity, block)) : Hooks.NONE;
    }

    // Answers the ticks the love lasts.
    private static byte[] loveMode(EventIn in) {
        Entity entity = in.entity();
        MagnetitePlayer player = in.player(in.i32());
        int ticks = in.i32();
        if (!(entity instanceof Animals animal)) {
            return Hooks.NONE;
        }
        EntityEnterLoveModeEvent event = Hooks.call(in, new EntityEnterLoveModeEvent(animal, player, ticks));
        return EventIn.result(event.isCancelled()).i32(event.getTicksInLove()).toBytes();
    }

    private static byte[] spell(EventIn in) {
        Entity entity = in.entity();
        Spellcaster.Spell spell = Spellcaster.Spell.values()[in.i32()];
        return entity instanceof Spellcaster caster ? ask(in, new EntitySpellCastEvent(caster, spell)) : Hooks.NONE;
    }

    // Answers the experience and whether the splash shows.
    private static byte[] expBottle(EventIn in) {
        Entity entity = in.entity();
        Entity victim = in.byId(in.i32());
        boolean hitBlock = in.flag();
        Block block = hitBlock ? in.block() : null;
        BlockFace face = hitBlock ? EventIn.face(in.i32()) : null;
        int amount = in.i32();
        if (!(entity instanceof ThrownExpBottle bottle)) {
            return Hooks.NONE;
        }
        ExpBottleEvent event = Hooks.call(in, new ExpBottleEvent(bottle, victim, block, face, amount));
        return EventIn.result(false).i32(event.getExperience()).i32(event.getShowEffect() ? 1 : 0).toBytes();
    }

    private static byte[] firework(EventIn in) {
        return in.entity() instanceof Firework rocket ? ask(in, new FireworkExplodeEvent(rocket)) : Hooks.NONE;
    }

    private static byte[] zap(EventIn in) {
        Entity entity = in.entity();
        Entity bolt = in.byId(in.i32());
        Entity into = in.entity();
        if (entity == null || into == null || !(bolt instanceof LightningStrike strike)) {
            return Hooks.NONE;
        }
        return ask(in, entity instanceof Pig pig && into instanceof PigZombie piglin
                ? new PigZapEvent(pig, strike, piglin) : new EntityZapEvent(entity, strike, into));
    }

    // Answers the ticks the piglin stays angry.
    private static byte[] piglinAnger(EventIn in) {
        Entity entity = in.entity();
        Entity target = in.byId(in.i32());
        int ticks = in.i32();
        if (!(entity instanceof PigZombie piglin)) {
            return Hooks.NONE;
        }
        PigZombieAngerEvent event = Hooks.call(in, new PigZombieAngerEvent(piglin, target, ticks));
        return EventIn.result(event.isCancelled()).i32(event.getNewAnger()).toBytes();
    }

    private static byte[] regrowWool(EventIn in) {
        return in.entity() instanceof Sheep sheep ? ask(in, new SheepRegrowWoolEvent(sheep)) : Hooks.NONE;
    }

    // Answers the profession the villager takes.
    private static byte[] career(EventIn in) {
        Entity entity = in.entity();
        Villager.Profession profession = Registry.VILLAGER_PROFESSION.get(NamespacedKey.minecraft(in.text()));
        boolean employed = in.flag();
        if (!(entity instanceof Villager villager) || profession == null) {
            return Hooks.NONE;
        }
        VillagerCareerChangeEvent event = Hooks.call(in, new VillagerCareerChangeEvent(villager, profession, employed
                ? VillagerCareerChangeEvent.ChangeReason.EMPLOYED
                : VillagerCareerChangeEvent.ChangeReason.LOSING_JOB));
        return EventIn.result(event.isCancelled()).text(event.getProfession().getKey().getKey()).toBytes();
    }

    // The event of the player comes first. Answers whether the egg hatches with the number and the type.
    private static byte[] eggHatch(EventIn in) {
        Entity entity = in.entity();
        MagnetitePlayer player = in.player(in.i32());
        boolean hatching = in.flag();
        byte count = (byte) in.i32();
        EntityType type = Registry.ENTITY_TYPE.get(NamespacedKey.fromString(in.text()));
        if (!(entity instanceof Egg egg) || type == null) {
            return Hooks.NONE;
        }
        if (player != null) {
            PlayerEggThrowEvent thrown = Hooks.call(in, new PlayerEggThrowEvent(player, egg, hatching, count, type));
            hatching = thrown.isHatching();
            count = hatching ? thrown.getNumHatches() : 0;
            type = thrown.getHatchingType();
        }
        ThrownEggHatchEvent event = Hooks.call(in, new ThrownEggHatchEvent(egg, hatching, count, type));
        return EventIn.result(false).i32(event.isHatching() ? 1 : 0).i32(event.getNumHatches())
                .text(event.getHatchingType().getKey().toString()).toBytes();
    }

    private static byte[] orbMerge(EventIn in) {
        return in.entity() instanceof ExperienceOrb target && in.entity() instanceof ExperienceOrb source
                ? ask(in, new ExperienceOrbMergeEvent(target, source)) : Hooks.NONE;
    }

    // Answers the cancel flag and whether the rest of the group is skipped.
    private static byte[] preSpawn(EventIn in) {
        EntityType type = Registry.ENTITY_TYPE.get(NamespacedKey.fromString(in.text()));
        Location at = in.block().getLocation();
        SpawnReason reason = MagnetiteMob.spawnReason(in.text());
        MagnetitePlayer player = in.player(in.i32());
        if (type == null) {
            return Hooks.NONE;
        }
        PreCreatureSpawnEvent event = Hooks.call(in, player != null ? new PhantomPreSpawnEvent(at, player, reason)
                : new PreCreatureSpawnEvent(at, type, reason));
        return new byte[] {(byte) (event.isCancelled() ? 1 | (event.shouldAbortSpawn() ? ABORT : 0) : 0)};
    }

    // Answers the radius in chunks.
    private static byte[] naturalSpawns(EventIn in) {
        MagnetitePlayer player = in.player(in.i32());
        byte radius = (byte) in.i32();
        if (player == null) {
            return Hooks.NONE;
        }
        var event = Hooks.call(in, new PlayerNaturallySpawnCreaturesEvent(player, radius));
        return EventIn.result(event.isCancelled()).i32(event.getSpawnRadius()).toBytes();
    }

    private static byte[] horseTrap(EventIn in) {
        Entity entity = in.entity();
        List<HumanEntity> players = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            MagnetitePlayer player = in.player(in.i32());
            if (player != null) {
                players.add(player);
            }
        }
        return entity instanceof SkeletonHorse horse ? ask(in, new SkeletonHorseTrapEvent(horse, players))
                : Hooks.NONE;
    }
}
