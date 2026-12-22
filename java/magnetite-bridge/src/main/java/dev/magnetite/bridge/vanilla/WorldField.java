package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;

/** Adds the way to the Bukkit world and server to Minecraft's level class. */
final class WorldField {

    /** The name of the field. */
    static final String NAME = "world";

    private static final String LEVEL = "net/minecraft/world/level/Level";
    private static final ClassDesc WORLD = ClassDesc.of("org.bukkit.craftbukkit.CraftWorld");
    private static final ClassDesc SERVER = ClassDesc.of("org.bukkit.craftbukkit.CraftServer");
    private static final ClassDesc BUKKIT = ClassDesc.of("org.bukkit.Bukkit");
    private static final ClassDesc API = ClassDesc.of("org.bukkit.Server");

    private static volatile boolean added;

    private WorldField() {
    }

    /** Tells whether the level class has the field. */
    static boolean added() {
        return added;
    }

    /** Adds the field to the level class before it loads. */
    static void add(ClassPatch patch) {
        patch.add(LEVEL, WorldField::patch);
    }

    /** Remembers whether the level class got the field. */
    static void check(ClassPatch patch) {
        added = patch.defined(LEVEL);
    }

    /** Returns a class with the field and the getter added. */
    static byte[] patch(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        ClassDesc owner = model.thisClass().asSymbol();
        return ClassFile.of().transformClass(model, ClassTransform.endHandler(type -> type
                .withField(NAME, WORLD, ClassFile.ACC_PRIVATE)
                .withMethodBody("getWorld", MethodTypeDesc.of(WORLD), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).getfield(owner, NAME, WORLD).areturn())
                .withMethodBody("getCraftServer", MethodTypeDesc.of(SERVER), ClassFile.ACC_PUBLIC,
                        code -> code.invokestatic(BUKKIT, "getServer", MethodTypeDesc.of(API)).checkcast(SERVER)
                                .areturn())));
    }
}
