package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.lang.classfile.ClassFile;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.Map;
import java.util.Set;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;

/** Checks which hidden members are found and opened. */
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

    /** Stands in for the class of every entity. */
    public static class Thing {
        /** Does the work of one tick. */
        public void tick() {
        }
    }

    /** Stands in for an entity class with its own tick. */
    public static class Walker extends Thing {
        @Override
        public void tick() {
        }
    }

    /** Stands in for an entity class that ticks like its parent. */
    public static class Runner extends Walker {
    }

    /** Stands in for an entity class of a plugin. */
    static class PluginRunner extends Runner {
    }

    @Test
    void aClassThatIsItsOwnParentEndsTheSearch() {
        PluginAccess access = new PluginAccess(PREFIX, PluginAccessTest::read);
        ClassDesc hidden = ClassDesc.ofInternalName(PREFIX + "Base");
        for (String[] pair : new String[][] {{"A", "B"}, {"B", "A"}, {"Self", "Self"}}) {
            access.scan(ClassFile.of().build(ClassDesc.of(pair[0]), type -> type
                    .withSuperclass(ClassDesc.of(pair[1]))
                    .withField("field", hidden, 0)
                    .withMethodBody("use", ConstantDescs.MTD_void, 0, code -> code
                            .aload(0)
                            .getfield(ClassDesc.of(pair[1]), "missing", hidden)
                            .pop()
                            .return_())));
        }
        assertEquals(Map.of(), access.hidden());
        assertEquals(Map.of(PREFIX + "Thing", Set.of(OwnMethod.TICK)), access.guarded(PREFIX + "Thing"));
    }

    @Test
    void findsTheTickAPluginClassInherits() {
        PluginAccess access = new PluginAccess(PREFIX, PluginAccessTest::read);
        access.scan(read(PREFIX + "PluginRunner"));
        access.scan(read(PREFIX + "PluginChild"));
        assertEquals(Map.of(PREFIX + "Thing", Set.of(OwnMethod.TICK), PREFIX + "Walker", Set.of(OwnMethod.TICK)),
                access.guarded(PREFIX + "Thing"));
    }

    /** Stands in for an entity class whose pushes a plugin changes. */
    public static class Pushed extends Walker {
        /** Moves away. */
        public void push(double x, double y, double z) {
        }

        /** Tells whether it moves away. */
        public boolean isPushable() {
            return true;
        }
    }

    /** Stands in for an entity class that is pushed like its parent. */
    public static class Heavy extends Pushed {
    }

    /** Stands in for a plugin class that is never pushed. */
    static class PluginHeavy extends Heavy {
        @Override
        public void push(double x, double y, double z) {
        }

        @Override
        public boolean isPushable() {
            return false;
        }
    }

    @Test
    void findsTheParentMethodsAPluginClassReplaces() {
        PluginAccess access = new PluginAccess(PREFIX, PluginAccessTest::read);
        access.scan(read(PREFIX + "PluginHeavy"));
        assertEquals(Map.of(PREFIX + "Thing", Set.of(OwnMethod.TICK), PREFIX + "Walker", Set.of(OwnMethod.TICK),
                PREFIX + "Pushed", Set.of(OwnMethod.PUSH)), access.guarded(PREFIX + "Thing"));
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
