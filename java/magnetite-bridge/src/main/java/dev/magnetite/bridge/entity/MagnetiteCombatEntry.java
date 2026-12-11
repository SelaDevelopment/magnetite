package dev.magnetite.bridge.entity;

import com.google.common.base.Preconditions;
import io.papermc.paper.world.damagesource.CombatEntry;
import io.papermc.paper.world.damagesource.FallLocationType;
import org.bukkit.damage.DamageSource;
import org.jspecify.annotations.Nullable;

/** One hit of a combat tracker, like the vanilla CombatEntry record. */
public record MagnetiteCombatEntry(DamageSource damageSource, float damage, @Nullable FallLocationType fallLocationType,
        float fallDistance) implements CombatEntry {

    /** Checks the source. */
    public MagnetiteCombatEntry {
        Preconditions.checkArgument(damageSource != null, "damageSource cannot be null");
    }

    @Override
    public DamageSource getDamageSource() {
        return damageSource;
    }

    @Override
    public float getDamage() {
        return damage;
    }

    @Override
    public @Nullable FallLocationType getFallLocationType() {
        return fallLocationType;
    }

    @Override
    public float getFallDistance() {
        return fallDistance;
    }

    /** Finds a fall location by its vanilla id, null for none or an unknown id. */
    static @Nullable FallLocationType fallLocation(String id) {
        return switch (id) {
            case "generic" -> FallLocationType.GENERIC;
            case "ladder" -> FallLocationType.LADDER;
            case "vines" -> FallLocationType.VINES;
            case "weeping_vines" -> FallLocationType.WEEPING_VINES;
            case "twisting_vines" -> FallLocationType.TWISTING_VINES;
            case "scaffolding" -> FallLocationType.SCAFFOLDING;
            case "other_climbable" -> FallLocationType.OTHER_CLIMBABLE;
            case "water" -> FallLocationType.WATER;
            default -> null;
        };
    }
}
