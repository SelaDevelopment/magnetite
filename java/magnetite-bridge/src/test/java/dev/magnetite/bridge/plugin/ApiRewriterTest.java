package dev.magnetite.bridge.plugin;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.constantpool.MemberRefEntry;
import java.lang.reflect.InvocationTargetException;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.BiFunction;
import java.util.stream.StreamSupport;
import org.junit.jupiter.api.Test;

/** Loads rewritten plugin classes. */
class ApiRewriterTest {

    /** Looks a word up in three kinds of maps. */
    public static final class Lookups implements BiFunction<String, AtomicInteger, Integer> {
        private final ConcurrentHashMap<String, Integer> concurrent = new ConcurrentHashMap<>();
        private final Map<String, Integer> plain = new HashMap<>();

        @Override
        public Integer apply(String word, AtomicInteger made) {
            Map<String, Integer> shared = concurrent;
            return concurrent.computeIfAbsent(word, w -> made.incrementAndGet())
                    + shared.computeIfAbsent(word, w -> made.incrementAndGet())
                    + plain.computeIfAbsent(word, w -> made.incrementAndGet());
        }
    }

    private static final class Loader extends ClassLoader {
        Loader() {
            super(ApiRewriterTest.class.getClassLoader());
        }

        Class<?> define(String name, byte[] bytes) {
            return defineClass(name, bytes, 0, bytes.length);
        }
    }

    private static byte[] bytes(Class<?> type) throws IOException {
        try (InputStream in = type.getResourceAsStream("ApiRewriterTest$" + type.getSimpleName() + ".class")) {
            return in.readAllBytes();
        }
    }

    private static boolean calls(byte[] type, String owner, String method) {
        return StreamSupport.stream(ClassFile.of().parse(type).constantPool().spliterator(), false)
                .anyMatch(e -> e instanceof MemberRefEntry ref && ref.owner().asInternalName().equals(owner)
                        && ref.name().equalsString(method));
    }

    @Test
    void mapCallsLookForTheValueFirst() throws ReflectiveOperationException, IOException {
        byte[] before = bytes(Lookups.class);
        assertTrue(calls(before, "java/util/Map", "computeIfAbsent"));
        Loader loader = new Loader();
        byte[] after = new ApiRewriter(loader).rewrite(before, loader);
        assertTrue(calls(after, "dev/magnetite/bridge/plugin/PluginMaps", "computeIfAbsent"));
        Object lookups = make(loader.define(Lookups.class.getName(), after));
        @SuppressWarnings("unchecked")
        BiFunction<String, AtomicInteger, Integer> plugin = (BiFunction<String, AtomicInteger, Integer>) lookups;
        AtomicInteger made = new AtomicInteger();
        assertEquals(1 + 1 + 2, plugin.apply("a", made));
        assertEquals(4, plugin.apply("a", made));
        assertEquals(2, made.get());
        assertEquals(3 + 3 + 4, plugin.apply("b", made));
    }

    private static Object make(Class<?> type) throws ReflectiveOperationException {
        assertFalse(type == Lookups.class);
        try {
            return type.getConstructor().newInstance();
        } catch (InvocationTargetException e) {
            throw new AssertionError(e.getCause());
        }
    }

    @Test
    void otherClassesStayAsTheyAre() throws IOException {
        byte[] bytes = bytes(Loader.class);
        assertSame(bytes, new ApiRewriter(getClass().getClassLoader()).rewrite(bytes, getClass().getClassLoader()));
    }
}
