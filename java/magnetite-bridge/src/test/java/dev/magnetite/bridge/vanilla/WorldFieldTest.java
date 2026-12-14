package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.io.IOException;
import java.io.InputStream;
import org.bukkit.craftbukkit.CraftWorld;
import org.junit.jupiter.api.Test;

/** Checks the field added to Minecraft's level class on a class of the test. */
class WorldFieldTest {

    /** Stands in for the level class. */
    public static class Plain {
        /** Returns a value that must survive. */
        public int value() {
            return 7;
        }
    }

    @Test
    void aPatchedClassHasTheWorldFieldAndKeepsItsMethods() throws ReflectiveOperationException, IOException {
        byte[] bytes;
        try (InputStream in = Plain.class.getResourceAsStream("WorldFieldTest$Plain.class")) {
            bytes = WorldField.patch(in.readAllBytes());
        }
        Class<?> patched = new ClassLoader(getClass().getClassLoader()) {
            Class<?> define() {
                return defineClass(Plain.class.getName(), bytes, 0, bytes.length);
            }
        }.define();
        Object made = patched.getConstructor().newInstance();
        assertEquals(CraftWorld.class, patched.getDeclaredField(WorldField.NAME).getType());
        assertNull(patched.getMethod("getWorld").invoke(made));
        assertEquals(7, patched.getMethod("value").invoke(made));
    }
}
