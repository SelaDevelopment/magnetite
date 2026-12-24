package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.entity.MagnetiteDamageSource;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.damage.DamageType;
import org.bukkit.event.entity.EntityDamageEvent.DamageCause;
import org.jspecify.annotations.Nullable;

/** Turns damage sources of Minecraft into those of Bukkit and back. */
final class HitSources {

    private HitSources() {
    }

    /** Returns the Bukkit source of a hit in a world. */
    static org.bukkit.damage.DamageSource bukkit(DamageSource source, World world) {
        MagnetiteDamageSource.Builder out = new MagnetiteDamageSource.Builder(
                Holders.bukkit(source.typeHolder(), DamageType.class)).withCause(knownCause(source));
        if (source.getEntity() != null) {
            out.withCausingEntity(LiveEntity.bukkit(source.getEntity()));
        }
        if (source.getDirectEntity() != null) {
            out.withDirectEntity(LiveEntity.bukkit(source.getDirectEntity()));
        }
        Vec3 from = source.sourcePositionRaw();
        if (from != null) {
            out.withDamageLocation(new Location(world, from.x, from.y, from.z));
        }
        return out.build();
    }

    /** Returns the Minecraft source of a hit. */
    static DamageSource minecraft(org.bukkit.damage.DamageSource source) {
        var type = Holders.minecraft(source.getDamageType(), Registries.DAMAGE_TYPE);
        Location at = source.getDamageLocation();
        Entity causing = handle(source.getCausingEntity());
        Entity direct = handle(source.getDirectEntity());
        if (causing == null && direct == null && at != null) {
            return new DamageSource(type, new Vec3(at.getX(), at.getY(), at.getZ()));
        }
        return new DamageSource(type, direct, causing);
    }

    private static @Nullable Entity handle(org.bukkit.entity.@Nullable Entity entity) {
        return entity instanceof CraftEntity known ? known.getHandle() : null;
    }

    // Reads the cause a plugin gave a damage source.
    private static @Nullable DamageCause knownCause(DamageSource source) {
        try {
            return (DamageCause) DamageSource.class.getField("knownCause").get(source);
        } catch (ReflectiveOperationException e) {
            return null;
        }
    }
}
