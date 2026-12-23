package dev.magnetite.bridge.world;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import org.bukkit.Material;
import org.bukkit.block.data.BlockData;
import org.bukkit.block.data.Waterlogged;
import org.bukkit.block.data.type.Beehive;
import org.bukkit.craftbukkit.block.data.CraftBlockData;
import org.junit.jupiter.api.Test;

/** Checks the classes made for block data interfaces. */
class BlockDataClassesTest {

    private Method called;
    private Object[] passed;

    @Test
    void everyInterfaceGetsAClassThatForwardsItsMethods() throws ReflectiveOperationException {
        Set<Class<? extends BlockData>> shapes = new HashSet<>(Set.of(BlockData.class));
        for (Material material : Material.values()) {
            if (BlockData.class.isAssignableFrom(material.data)) {
                shapes.add(material.data.asSubclass(BlockData.class));
            }
        }
        assertTrue(shapes.size() > 50, "the materials name their interfaces");
        for (Class<? extends BlockData> shape : shapes) {
            BlockData data = BlockDataClasses.make(shape, (self, method, args) -> {
                called = method;
                passed = args;
                return sample(method.getReturnType());
            });
            assertInstanceOf(CraftBlockData.class, data);
            assertInstanceOf(shape, data);
            for (Method method : shape.getMethods()) {
                if (!Modifier.isAbstract(method.getModifiers())) {
                    continue;
                }
                Object[] args = Arrays.stream(method.getParameterTypes()).map(BlockDataClassesTest::sample).toArray();
                assertEquals(sample(method.getReturnType()), method.invoke(data, args), method.toString());
                assertEquals(method.getName(), called.getName());
                assertArrayEquals(args, passed, method.toString());
            }
        }
    }

    @Test
    void anInterfaceKeepsOneClassAndErrorsPassThrough() {
        IllegalStateException thrown = new IllegalStateException("no");
        BlockData first = BlockDataClasses.make(Waterlogged.class, (self, method, args) -> {
            throw thrown;
        });
        BlockData second = BlockDataClasses.make(Waterlogged.class, (self, method, args) -> self == args[0]);
        assertSame(first.getClass(), second.getClass());
        assertSame(thrown, assertThrows(IllegalStateException.class, first::getMaterial));
        assertTrue(second.equals(second));
    }

    @Test
    void pluginsFindTheClassByName() {
        Class<?> found = BlockDataClasses.find("org.bukkit.craftbukkit.block.impl.CraftBeehive");
        BlockData made = BlockDataClasses.make(Beehive.class, (self, method, args) -> 5);
        assertSame(made.getClass(), found);
        assertEquals("org.bukkit.craftbukkit.block.impl.CraftBeehive", found.getName());
        assertEquals(5, ((Beehive) found.cast(made)).getHoneyLevel());
        assertNull(BlockDataClasses.find("org.bukkit.craftbukkit.block.impl.CraftNothing"));
        assertNull(BlockDataClasses.find("org.bukkit.craftbukkit.block.CraftBlock"));
    }

    // A value of a type that is not its default.
    private static Object sample(Class<?> type) {
        if (type == boolean.class) {
            return true;
        }
        if (type == int.class) {
            return 7;
        }
        if (type == float.class) {
            return 1.5F;
        }
        return type == String.class ? "text" : null;
    }
}
