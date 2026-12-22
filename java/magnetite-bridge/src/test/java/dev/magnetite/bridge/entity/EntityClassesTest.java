package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertSame;

import java.lang.reflect.InvocationHandler;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftLivingEntity;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Item;
import org.bukkit.entity.Zombie;
import org.junit.jupiter.api.Test;

/** Checks the classes made for entity interfaces. */
class EntityClassesTest {

    private static final InvocationHandler SEVEN = (self, method, args) -> switch (method.getName()) {
        case "getEntityId" -> 7;
        case "hashCode" -> 3;
        case "equals" -> self == args[0];
        default -> throw new UnsupportedOperationException(method.getName());
    };

    @Test
    void mobsAndThingsExtendTheCraftClasses() {
        Entity zombie = EntityClasses.make(Zombie.class, SEVEN);
        assertInstanceOf(Zombie.class, zombie);
        assertInstanceOf(CraftLivingEntity.class, zombie);
        assertEquals("org.bukkit.craftbukkit.entity.CraftZombie", zombie.getClass().getName());
        assertEquals(7, zombie.getEntityId());
        Entity item = EntityClasses.make(Item.class, SEVEN);
        assertInstanceOf(CraftEntity.class, item);
        assertEquals("CraftItem", item.getClass().getSimpleName());
    }

    @Test
    void anInterfaceKeepsOneClass() {
        assertSame(EntityClasses.make(Zombie.class, SEVEN).getClass(),
                EntityClasses.make(Zombie.class, SEVEN).getClass());
    }
}
