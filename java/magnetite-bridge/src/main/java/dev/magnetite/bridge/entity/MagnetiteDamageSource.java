package dev.magnetite.bridge.entity;

import java.util.function.Consumer;
import net.kyori.adventure.pointer.Pointers;
import org.bukkit.Location;
import org.bukkit.damage.DamageSource;
import org.bukkit.damage.DamageType;
import org.bukkit.entity.Entity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;
import org.bukkit.event.entity.EntityDamageEvent.DamageCause;
import org.jspecify.annotations.Nullable;

/** A damage source built by plugins that only carries data. */
public record MagnetiteDamageSource(DamageType type, @Nullable Entity causing, @Nullable Entity direct,
        @Nullable Location location, Pointers context, @Nullable DamageCause cause) implements DamageSource {

    /** Creates a source whose cause follows from its type. */
    public MagnetiteDamageSource(DamageType type, @Nullable Entity causing, @Nullable Entity direct,
            @Nullable Location location, Pointers context) {
        this(type, causing, direct, location, context, null);
    }

    @Override
    public DamageType getDamageType() {
        return type;
    }

    @Override
    public @Nullable Entity getCausingEntity() {
        return causing;
    }

    @Override
    public @Nullable Entity getDirectEntity() {
        return direct;
    }

    @Override
    public @Nullable Location getDamageLocation() {
        return location == null ? null : location.clone();
    }

    @Override
    public @Nullable Location getSourceLocation() {
        if (location != null) {
            return location.clone();
        }
        return direct == null ? null : direct.getLocation();
    }

    @Override
    public boolean isIndirect() {
        return causing != direct;
    }

    @Override
    public float getFoodExhaustion() {
        return type.getExhaustion();
    }

    @Override
    public boolean scalesWithDifficulty() {
        return switch (type.getDamageScaling()) {
            case NEVER -> false;
            case ALWAYS -> true;
            case WHEN_CAUSED_BY_LIVING_NON_PLAYER ->
                causing instanceof LivingEntity && !(causing instanceof Player);
        };
    }

    @Override
    public Pointers getDamageContext() {
        return context;
    }

    /** Builder handed out by DamageSource builder. */
    public static final class Builder implements DamageSource.Builder {

        private final DamageType type;
        private @Nullable Entity causing;
        private @Nullable Entity direct;
        private @Nullable Location location;
        private final Pointers.Builder context = Pointers.builder();
        private @Nullable DamageCause cause;

        /** Starts a builder. */
        public Builder(DamageType type) {
            this.type = type;
        }

        @Override
        public DamageSource.Builder withCausingEntity(Entity entity) {
            causing = entity;
            return this;
        }

        @Override
        public DamageSource.Builder withDirectEntity(Entity entity) {
            direct = entity;
            return this;
        }

        @Override
        public DamageSource.Builder withDamageLocation(Location location) {
            this.location = location.clone();
            return this;
        }

        @Override
        public DamageSource.Builder withDamageContext(Consumer<Pointers.Builder> builder) {
            builder.accept(context);
            return this;
        }

        /** Sets the cause that damage events report. */
        public Builder withCause(@Nullable DamageCause given) {
            cause = given;
            return this;
        }

        @Override
        public DamageSource build() {
            return new MagnetiteDamageSource(type, causing, direct, location, context.build(), cause);
        }
    }
}
