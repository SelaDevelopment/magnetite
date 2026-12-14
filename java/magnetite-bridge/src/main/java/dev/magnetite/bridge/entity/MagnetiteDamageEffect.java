package dev.magnetite.bridge.entity;

import org.bukkit.Sound;
import org.bukkit.damage.DamageEffect;
import org.jspecify.annotations.Nullable;

/** The damage effects of vanilla, each with the sound a player makes when hurt. */
public enum MagnetiteDamageEffect implements DamageEffect {
    HURT,
    THORNS,
    DROWNING,
    BURNING,
    POKING,
    FREEZING;

    /** Finds an effect by its vanilla name, ignoring case. */
    public static @Nullable MagnetiteDamageEffect byId(String id) {
        for (MagnetiteDamageEffect effect : values()) {
            if (effect.name().equalsIgnoreCase(id)) {
                return effect;
            }
        }
        return null;
    }

    @Override
    public Sound getSound() {
        return switch (this) {
            case HURT, THORNS -> Sound.ENTITY_PLAYER_HURT;
            case DROWNING -> Sound.ENTITY_PLAYER_HURT_DROWN;
            case BURNING -> Sound.ENTITY_PLAYER_HURT_ON_FIRE;
            case POKING -> Sound.ENTITY_PLAYER_HURT_SWEET_BERRY_BUSH;
            case FREEZING -> Sound.ENTITY_PLAYER_HURT_FREEZE;
        };
    }
}
