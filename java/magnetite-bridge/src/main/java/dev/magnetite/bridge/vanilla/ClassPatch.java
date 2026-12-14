package dev.magnetite.bridge.vanilla;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.AccessFlags;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.FieldModel;
import java.lang.classfile.FieldTransform;
import java.lang.invoke.MethodHandles;
import java.util.Set;
import java.util.function.UnaryOperator;
import java.util.logging.Level;
import java.util.logging.Logger;

/** Defines changed copies of Minecraft classes, which must happen before anything loads them. */
final class ClassPatch {

    private ClassPatch() {
    }

    /** Defines a class with a change, next to a class of its package. Logs what plugins miss when it fails. */
    static boolean define(String type, String neighbor, UnaryOperator<byte[]> change, String missing) {
        ClassLoader loader = ClassPatch.class.getClassLoader();
        String file = type.replace('.', '/') + ".class";
        try (InputStream in = loader.getResourceAsStream(file)) {
            if (in == null) {
                throw new FileNotFoundException(file);
            }
            // Any type of the package gives the right to define classes in it.
            Class<?> near = Class.forName(type.substring(0, type.lastIndexOf('.') + 1) + neighbor, false, loader);
            MethodHandles.privateLookupIn(near, MethodHandles.lookup()).defineClass(change.apply(in.readAllBytes()));
            return true;
        } catch (IOException | ReflectiveOperationException | LinkageError e) {
            Logger.getLogger("Magnetite").log(Level.WARNING, missing, e);
            return false;
        }
    }

    /** Returns a class with some fields made public. */
    static byte[] publish(byte[] original, Set<String> fields) {
        FieldTransform open = (builder, element) -> {
            if (element instanceof AccessFlags flags) {
                builder.withFlags(flags.flagsMask() & ~(ClassFile.ACC_PRIVATE | ClassFile.ACC_PROTECTED)
                        | ClassFile.ACC_PUBLIC);
            } else {
                builder.with(element);
            }
        };
        ClassTransform change = (builder, element) -> {
            if (element instanceof FieldModel field && fields.contains(field.fieldName().stringValue())) {
                builder.transformField(field, open);
            } else {
                builder.with(element);
            }
        };
        return ClassFile.of().transformClass(ClassFile.of().parse(original), change);
    }
}
