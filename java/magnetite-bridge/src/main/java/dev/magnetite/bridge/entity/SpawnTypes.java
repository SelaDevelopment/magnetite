package dev.magnetite.bridge.entity;

import java.util.HashMap;
import java.util.Map;
import org.bukkit.entity.AbstractArrow;
import org.bukkit.entity.AbstractCow;
import org.bukkit.entity.AbstractCubeMob;
import org.bukkit.entity.AbstractHorse;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityType;
import org.bukkit.entity.Fireball;
import org.bukkit.entity.Minecart;
import org.bukkit.entity.SizedFireball;
import org.bukkit.entity.ThrownPotion;
import org.bukkit.entity.TippedArrow;

/** The entity type a plugin means when it spawns by class. */
public final class SpawnTypes {

    private static final Map<Class<?>, EntityType> TYPES = types();

    private SpawnTypes() {
    }

    /** The type of a class or of the general class it stands for. */
    public static EntityType of(Class<? extends Entity> cls) {
        EntityType type = TYPES.get(cls);
        if (type == null) {
            throw new IllegalArgumentException("Cannot spawn an entity for " + cls.getName());
        }
        return type;
    }

    @SuppressWarnings("deprecation")
    private static Map<Class<?>, EntityType> types() {
        Map<Class<?>, EntityType> out = new HashMap<>();
        for (EntityType type : EntityType.values()) {
            if (type != EntityType.UNKNOWN && type.getEntityClass() != null) {
                out.putIfAbsent(type.getEntityClass(), type);
            }
        }
        // General classes stand for their most common entity.
        out.putIfAbsent(AbstractArrow.class, EntityType.ARROW);
        out.putIfAbsent(TippedArrow.class, EntityType.ARROW);
        out.putIfAbsent(AbstractHorse.class, EntityType.HORSE);
        out.putIfAbsent(AbstractCow.class, EntityType.COW);
        out.putIfAbsent(AbstractCubeMob.class, EntityType.SLIME);
        out.putIfAbsent(Fireball.class, EntityType.FIREBALL);
        out.putIfAbsent(SizedFireball.class, EntityType.FIREBALL);
        out.putIfAbsent(ThrownPotion.class, EntityType.SPLASH_POTION);
        out.putIfAbsent(Minecart.class, EntityType.MINECART);
        return Map.copyOf(out);
    }
}
