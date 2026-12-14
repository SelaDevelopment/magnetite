package dev.magnetite.bridge.server;

import org.bukkit.entity.Entity;
import org.bukkit.entity.Projectile;
import org.bukkit.entity.TNTPrimed;
import org.bukkit.entity.ThrownPotion;
import org.bukkit.event.entity.EntityDamageEvent.DamageCause;

/** The Bukkit cause of a hit by its damage type and what dealt it. */
final class DamageCauses {

    private DamageCauses() {
    }

    /** True for damage that is a block event even when no block is known. */
    static boolean alwaysBlock(String type) {
        return type.equals("out_of_world") || type.equals("lava");
    }

    /** The cause of a hit an entity dealt. */
    @SuppressWarnings("deprecation")
    static DamageCause byEntity(String type, Entity damager) {
        if (type.equals("explosion") || type.equals("player_explosion") || type.equals("fireworks")) {
            return damager instanceof TNTPrimed ? DamageCause.BLOCK_EXPLOSION : DamageCause.ENTITY_EXPLOSION;
        }
        if (damager instanceof Projectile) {
            return damager instanceof ThrownPotion ? DamageCause.MAGIC : DamageCause.PROJECTILE;
        }
        return switch (type) {
            case "thorns" -> DamageCause.THORNS;
            case "sonic_boom" -> DamageCause.SONIC_BOOM;
            case "falling_stalactite", "falling_block", "falling_anvil" -> DamageCause.FALLING_BLOCK;
            case "lightning_bolt" -> DamageCause.LIGHTNING;
            case "dragon_breath" -> DamageCause.DRAGON_BREATH;
            case "magic" -> DamageCause.MAGIC;
            default -> DamageCause.ENTITY_ATTACK;
        };
    }

    /** The cause of a hit a block dealt. */
    static DamageCause byBlock(String type) {
        return switch (type) {
            case "out_of_world" -> DamageCause.VOID;
            case "lava" -> DamageCause.LAVA;
            case "cactus", "sweet_berry_bush", "stalagmite", "hot_floor", "campfire" -> DamageCause.CONTACT;
            case "magic" -> DamageCause.MAGIC;
            case "in_fire" -> DamageCause.FIRE;
            case "bad_respawn_point" -> DamageCause.BLOCK_EXPLOSION;
            default -> DamageCause.CUSTOM;
        };
    }

    /** The cause of a hit that neither an entity nor a block dealt. */
    static DamageCause alone(String type) {
        return switch (type) {
            case "starve" -> DamageCause.STARVATION;
            case "wither" -> DamageCause.WITHER;
            case "in_wall" -> DamageCause.SUFFOCATION;
            case "drown" -> DamageCause.DROWNING;
            case "on_fire" -> DamageCause.FIRE_TICK;
            case "magic" -> DamageCause.MAGIC;
            case "fall" -> DamageCause.FALL;
            case "fly_into_wall" -> DamageCause.FLY_INTO_WALL;
            case "cramming" -> DamageCause.CRAMMING;
            case "dry_out" -> DamageCause.DRYOUT;
            case "freeze" -> DamageCause.FREEZE;
            case "generic_kill" -> DamageCause.KILL;
            case "outside_border" -> DamageCause.WORLD_BORDER;
            default -> DamageCause.CUSTOM;
        };
    }
}
