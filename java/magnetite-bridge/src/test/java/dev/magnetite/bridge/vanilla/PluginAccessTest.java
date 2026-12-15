package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.Map;
import java.util.Set;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;

/** Checks which hidden members are found and opened, on classes of the test. */
class PluginAccessTest {

    private static final String PREFIX = "dev/magnetite/bridge/vanilla/PluginAccessTest$";

    /** Stands in for a Minecraft class with hidden members. */
    public static class Base {
        protected static final String SHARED = "shared".toString();
        public final int open = 1;
        private final String named = "named".toString();
        private final int kept = 7;
        final String near = "near".toString();
        final String own = "own".toString();

        private String join(String end) {
            return named + kept + end;
        }

        /** Reads the members from inside. */
        public String inside() {
            return join("!");
        }
    }

    /** Stands in for a Minecraft class whose parent holds the members. */
    public static class Child extends Base {
    }

    /** Stands in for a hidden Minecraft class. */
    static class Hidden {
    }

    /** Stands in for a plugin class. */
    static class Plugin {
        String use(Base base, Child child) {
            return base.named + base.join("") + child.open + Child.SHARED + new Hidden();
        }
    }

    /** Stands in for a plugin class with a Minecraft parent. */
    static class PluginChild extends Base {
        final String own = "mine".toString();

        String use() {
            return near + own;
        }
    }

    private static byte @Nullable [] read(String type) {
        try (InputStream in = PluginAccessTest.class.getClassLoader().getResourceAsStream(type + ".class")) {
            return in == null ? null : in.readAllBytes();
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }

    @Test
    void findsTheHiddenMembersAPluginNames() {
        PluginAccess access = new PluginAccess(PREFIX, PluginAccessTest::read);
        access.scan(read(PREFIX + "Plugin"));
        Map<String, Set<String>> hidden = access.hidden();
        assertEquals(Set.of("namedLjava/lang/String;", "join(Ljava/lang/String;)Ljava/lang/String;",
                "SHAREDLjava/lang/String;"), hidden.get(PREFIX + "Base"));
        assertTrue(hidden.containsKey(PREFIX + "Hidden"));
        assertTrue(!hidden.containsKey(PREFIX + "Child"), "open classes without hidden members stay as they are");
    }

    @Test
    void findsTheHiddenMembersAPluginNamesThroughItsOwnClass() {
        PluginAccess access = new PluginAccess(PREFIX + "Base", PluginAccessTest::read);
        access.scan(read(PREFIX + "PluginChild"));
        assertEquals(Map.of(PREFIX + "Base", Set.of("nearLjava/lang/String;")), access.hidden());
    }

    @Test
    void opensOnlyTheNamedMembers() throws ReflectiveOperationException {
        byte[] bytes = PluginAccess.publish(read(PREFIX + "Base"), Set.of("namedLjava/lang/String;",
                "SHAREDLjava/lang/String;", "join(Ljava/lang/String;)Ljava/lang/String;"));
        Class<?> opened = new ClassLoader(getClass().getClassLoader()) {
            Class<?> define() {
                return defineClass(Base.class.getName(), bytes, 0, bytes.length);
            }
        }.define();
        Object made = opened.getConstructor().newInstance();
        Field named = opened.getField("named");
        assertEquals("named", named.get(made));
        named.set(made, "changed");
        assertEquals("changed7!", opened.getMethod("inside").invoke(made));
        assertEquals("changed7?", opened.getMethod("join", String.class).invoke(made, "?"));
        assertEquals("shared", opened.getField("SHARED").get(null));
        assertTrue(Modifier.isFinal(opened.getField("SHARED").getModifiers()), "constants stay constants");
        assertTrue(Modifier.isPrivate(opened.getDeclaredField("kept").getModifiers()));
    }
}
