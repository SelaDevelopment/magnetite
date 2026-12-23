package dev.magnetite.bridge.entity;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.bridge.ShapeClass;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftLivingEntity;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Item;
import org.bukkit.entity.Villager;
import org.bukkit.entity.Zombie;
import org.junit.jupiter.api.Test;

/** Checks the classes made for entity interfaces. */
class EntityClassesTest {

    /** A written parent. */
    public abstract static class Named extends HandledEntity {

        /** Creates the object with the methods its class numbers. */
        protected Named(InvocationHandler handler, Method[] methods) {
            super(handler, methods);
        }
    }

    /** An interface with a body. */
    public interface Upper {

        /** Has a body. */
        default String body() {
            return "";
        }

        /** Has none. */
        String open();
    }

    /** An interface that writes the body again. */
    public interface Lower extends Upper {

        @Override
        default String body() {
            return "";
        }

        /** Has none. */
        String more();
    }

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

    @Test
    void classesPluginsLookUpHaveTheirParents() throws ReflectiveOperationException {
        Class<?> villager = EntityClasses.find("org.bukkit.craftbukkit.entity.CraftVillager");
        assertSame(villager, EntityClasses.make(Villager.class, SEVEN).getClass());
        assertEquals("CraftAbstractVillager", villager.getSuperclass().getSimpleName());
        Class<?> mob = EntityClasses.find("org.bukkit.craftbukkit.entity.CraftMob");
        assertTrue(mob.isAssignableFrom(villager));
        assertNull(EntityClasses.find("org.bukkit.craftbukkit.entity.CraftNothing"));
    }

    @Test
    void aBodyBelowReplacesTheOneOfTheParent() {
        InvocationHandler bodies = (self, method, args) -> method.isDefault()
                ? method.getDeclaringClass().getSimpleName() : method.getName();
        ShapeClass<Named> root = ShapeClass.root(Named.class);
        ShapeClass<Named> upper = root.child(Named.class.getName() + "Upper", Upper.class, type -> { });
        ShapeClass<Named> lower = upper.child(Named.class.getName() + "Lower", Lower.class, type -> { });
        assertEquals("Upper", ((Upper) upper.make(bodies)).body());
        assertEquals("Lower", ((Upper) lower.make(bodies)).body());
        assertEquals("open", ((Upper) lower.make(bodies)).open());
        assertEquals("more", ((Lower) lower.make(bodies)).more());
    }

    @Test
    void everyClassCanBeMade() throws IOException {
        try (InputStream in = EntityClasses.class.getResourceAsStream("craft-entities.txt")) {
            for (String line : new String(in.readAllBytes(), StandardCharsets.UTF_8).lines().toList()) {
                String name = "org.bukkit.craftbukkit.entity." + line.split(" ")[0];
                assertEquals(name, EntityClasses.find(name).getName());
            }
        }
    }
}
