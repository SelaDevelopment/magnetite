package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Modifier;
import java.util.Set;
import org.junit.jupiter.api.Test;

/** Checks the fields opened in Minecraft classes on a class of the test. */
class ClassPatchTest {

    /** Stands in for the map data class. */
    public static class Plain {
        private final String opened = "viewers".toString();
        private final int kept = 7;

        /** Reads both fields. */
        public String both() {
            return opened + kept;
        }
    }

    @Test
    void onlyTheNamedFieldsBecomePublic() throws ReflectiveOperationException, IOException {
        byte[] bytes;
        try (InputStream in = Plain.class.getResourceAsStream("ClassPatchTest$Plain.class")) {
            bytes = ClassPatch.publish(in.readAllBytes(), Set.of("opened"));
        }
        Class<?> patched = new ClassLoader(getClass().getClassLoader()) {
            Class<?> define() {
                return defineClass(Plain.class.getName(), bytes, 0, bytes.length);
            }
        }.define();
        Object made = patched.getConstructor().newInstance();
        assertEquals("viewers", patched.getField("opened").get(made));
        assertTrue(Modifier.isFinal(patched.getField("opened").getModifiers()));
        assertTrue(Modifier.isPrivate(patched.getDeclaredField("kept").getModifiers()));
        assertEquals("viewers7", patched.getMethod("both").invoke(made));
    }
}
