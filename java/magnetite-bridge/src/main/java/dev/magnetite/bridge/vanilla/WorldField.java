package dev.magnetite.bridge.vanilla;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.util.logging.Level;
import java.util.logging.Logger;

/** Adds the Bukkit world field and its getter to Minecraft's level class, where plugins look for them. */
final class WorldField {

    /** The name of the field. */
    static final String NAME = "world";

    private static final String PACKAGE = "net.minecraft.world.level.";
    private static final ClassDesc WORLD = ClassDesc.of("org.bukkit.craftbukkit.CraftWorld");

    private static volatile boolean added;

    private WorldField() {
    }

    /** Tells whether the level class has the field. */
    static boolean added() {
        return added;
    }

    /** Defines the level class with the field. Must run before anything loads that class. */
    static void add() {
        ClassLoader loader = WorldField.class.getClassLoader();
        String file = PACKAGE.replace('.', '/') + "Level.class";
        try (InputStream in = loader.getResourceAsStream(file)) {
            if (in == null) {
                throw new FileNotFoundException(file);
            }
            // Any type of the package gives the right to define classes in it.
            Class<?> neighbor = Class.forName(PACKAGE + "LevelHeightAccessor", false, loader);
            MethodHandles.privateLookupIn(neighbor, MethodHandles.lookup()).defineClass(patch(in.readAllBytes()));
            added = true;
        } catch (IOException | ReflectiveOperationException | LinkageError e) {
            Logger.getLogger("Magnetite").log(Level.WARNING,
                    "Minecraft's level class has no Bukkit world field, plugins that read it will fail", e);
        }
    }

    /** Returns a class with the field and the getter added. */
    static byte[] patch(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        ClassDesc owner = model.thisClass().asSymbol();
        return ClassFile.of().transformClass(model, ClassTransform.endHandler(type -> type
                .withField(NAME, WORLD, ClassFile.ACC_PRIVATE)
                .withMethodBody("getWorld", MethodTypeDesc.of(WORLD), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).getfield(owner, NAME, WORLD).areturn())));
    }
}
