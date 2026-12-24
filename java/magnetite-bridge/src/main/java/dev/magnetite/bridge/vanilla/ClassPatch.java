package dev.magnetite.bridge.vanilla;

import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassHierarchyResolver;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.reflect.InaccessibleObjectException;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.UnaryOperator;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Changes to Minecraft classes. */
final class ClassPatch {

    /** Changes method bodies without loading the classes they name. */
    static final ClassFile BODIES = ClassFile.of(ClassFile.ClassHierarchyResolverOption.of(
            ClassHierarchyResolver.ofResourceParsing(ClassPatch.class.getClassLoader())));

    private static final String MINECRAFT = "net/minecraft/";

    private final Map<String, UnaryOperator<byte[]>> changes = new HashMap<>();
    private final Set<String> visited = new HashSet<>();
    private final Set<String> defined = new HashSet<>();
    private final Map<String, byte[]> made = new HashMap<>();

    /** Adds a change to a class. */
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

    /** Takes over the changes a jar on the class path holds. */
    void accept(Set<String> types) {
        defined.addAll(types);
    }

    /** Returns the changed classes. */
    Map<String, byte[]> made() {
        return made;
    }

    private void define(String type) {
        if (!type.startsWith(MINECRAFT) || !visited.add(type)) {
            return;
        }
        byte[] original = read(type);
        if (original == null) {
            return;
        }
        // A class loads its parents.
        ClassModel model = ClassFile.of().parse(original);
        model.superclass().map(ClassEntry::asInternalName).ifPresent(this::define);
        model.interfaces().forEach(parent -> define(parent.asInternalName()));
        UnaryOperator<byte[]> change = changes.get(type);
        if (change == null) {
            return;
        }
        try {
            byte[] changed = change.apply(original);
            // A lookup would link the class at once.
            Method define = ClassLoader.class.getDeclaredMethod("defineClass", String.class, byte[].class,
                    int.class, int.class);
            define.setAccessible(true);
            define.invoke(ClassPatch.class.getClassLoader(), type.replace('/', '.'), changed, 0, changed.length);
            defined.add(type);
            made.put(type, changed);
        } catch (ReflectiveOperationException | InaccessibleObjectException | IllegalArgumentException e) {
            Logger.getLogger("Magnetite").log(Level.WARNING,
                    "Could not open " + type.replace('/', '.') + ", plugins that use its internals may fail", e);
        }
    }

    /** Adds members to a class. */
    static byte[] append(byte[] original, Consumer<ClassBuilder> members) {
        return ClassFile.of().transformClass(ClassFile.of().parse(original), ClassTransform.endHandler(members));
    }

    /** Reads a Minecraft class. */
    static byte @Nullable [] read(String type) {
        try (InputStream in = ClassPatch.class.getClassLoader().getResourceAsStream(type + ".class")) {
            return in == null ? null : in.readAllBytes();
        } catch (IOException e) {
            return null;
        }
    }
}
