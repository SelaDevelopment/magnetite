package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;

/** Adds the Bukkit world field and its getter to Minecraft's level class, where plugins look for them. */
final class WorldField {

    /** The name of the field. */
    static final String NAME = "world";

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
        added = ClassPatch.define("net.minecraft.world.level.Level", "LevelHeightAccessor", WorldField::patch,
                "Minecraft's level class has no Bukkit world field, plugins that read it will fail");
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
