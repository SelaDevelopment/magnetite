package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.ShapeClass;
import java.lang.reflect.InvocationHandler;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftLivingEntity;
import org.bukkit.entity.Entity;
import org.bukkit.entity.HumanEntity;
import org.bukkit.entity.LivingEntity;
import org.bukkit.entity.Player;

/** Makes one CraftEntity class per entity interface. */
public final class EntityClasses {

    private static final String PREFIX = CraftEntity.class.getPackageName() + ".Craft";
    // Interfaces whose class name is taken.
    private static final Set<Class<?>> TAKEN = Set.of(Entity.class, LivingEntity.class, HumanEntity.class,
            Player.class);
    private static final Map<Class<?>, ShapeClass<? extends CraftEntity>> MADE = new ConcurrentHashMap<>();

    private EntityClasses() {
    }

    /** Makes an entity of an interface that answers through a handler. */
    public static Entity make(Class<? extends Entity> shape, InvocationHandler handler) {
        return MADE.computeIfAbsent(shape, EntityClasses::named).make(handler);
    }

    private static ShapeClass<? extends CraftEntity> named(Class<?> shape) {
        String name = PREFIX + shape.getSimpleName() + (TAKEN.contains(shape) ? "$Made" : "");
        Class<? extends CraftEntity> parent = LivingEntity.class.isAssignableFrom(shape)
                ? CraftLivingEntity.class : CraftEntity.class;
        return ShapeClass.of(parent, name, shape, true);
    }
}
