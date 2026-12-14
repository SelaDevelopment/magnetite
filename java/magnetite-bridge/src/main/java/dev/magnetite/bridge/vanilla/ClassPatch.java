package dev.magnetite.bridge.vanilla;

import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.reflect.InaccessibleObjectException;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.UnaryOperator;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Changes to Minecraft classes, which must happen before anything loads them. */
final class ClassPatch {

    private static final String MINECRAFT = "net/minecraft/";

    private final Map<String, UnaryOperator<byte[]>> changes = new HashMap<>();
    private final Set<String> visited = new HashSet<>();
    private final Set<String> defined = new HashSet<>();

    /** Adds a change to a class, named with slashes, after the changes it already has. */
    void add(String type, UnaryOperator<byte[]> change) {
        changes.merge(type, change, (first, then) -> bytes -> then.apply(first.apply(bytes)));
    }

    /** Defines every changed class and leaves it unlinked. */
    void define() {
        for (String type : List.copyOf(changes.keySet())) {
            define(type);
        }
    }

    /** Tells whether the changes of a class were made. */
    boolean defined(String type) {
        return defined.contains(type);
    }

    private void define(String type) {
        if (!type.startsWith(MINECRAFT) || !visited.add(type)) {
            return;
        }
        byte[] original = read(type);
        if (original == null) {
            return;
        }
        // A class loads its parents, so their changes come first.
        ClassModel model = ClassFile.of().parse(original);
        model.superclass().map(ClassEntry::asInternalName).ifPresent(this::define);
        model.interfaces().forEach(parent -> define(parent.asInternalName()));
        UnaryOperator<byte[]> change = changes.get(type);
        if (change == null) {
            return;
        }
        try {
            byte[] changed = change.apply(original);
            // A lookup would link the class at once, which loads classes that still wait for their change.
            Method define = ClassLoader.class.getDeclaredMethod("defineClass", String.class, byte[].class,
                    int.class, int.class);
            define.setAccessible(true);
            define.invoke(ClassPatch.class.getClassLoader(), type.replace('/', '.'), changed, 0, changed.length);
            defined.add(type);
        } catch (ReflectiveOperationException | InaccessibleObjectException | IllegalArgumentException e) {
            Logger.getLogger("Magnetite").log(Level.WARNING,
                    "Could not open " + type.replace('/', '.') + ", plugins that use its internals may fail", e);
        }
    }

    /** Reads a Minecraft class, or null when Mojang's jar has none of that name. */
    static byte @Nullable [] read(String type) {
        try (InputStream in = ClassPatch.class.getClassLoader().getResourceAsStream(type + ".class")) {
            return in == null ? null : in.readAllBytes();
        } catch (IOException e) {
            return null;
        }
    }
}
