package dev.magnetite.bridge.plugin;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertSame;

import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeBuilder;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.DirectMethodHandleDesc;
import java.lang.constant.MethodHandleDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandle;
import java.util.Arrays;
import java.util.function.Consumer;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Particle;
import org.bukkit.World;
import org.bukkit.entity.EntityType;
import org.junit.jupiter.api.Test;

/** Runs classes that use names the plugin API no longer has. */
class OldApiTest {

    private static final ClassDesc TYPE = ClassDesc.of("dev.magnetite.bridge.plugin.OldApiPlugin");
    private static final ClassDesc ENTITY_TYPE = ClassDesc.of("org.bukkit.entity.EntityType");
    private static final ClassDesc MATERIAL = ClassDesc.of("org.bukkit.Material");
    private static final ClassDesc PARTICLE = ClassDesc.of("org.bukkit.Particle");
    private static final ClassDesc WORLD = ClassDesc.of("org.bukkit.World");

    private static final class Loader extends ClassLoader {
        Loader() {
            super(OldApiTest.class.getClassLoader());
        }

        Class<?> define(byte[] bytes) {
            byte[] now = new ApiRewriter(getParent()).rewrite(bytes, this);
            return defineClass(null, now, 0, now.length);
        }
    }

    private static Class<?> plugin(MethodTypeDesc type, Consumer<CodeBuilder> code) {
        byte[] bytes = ClassFile.of().build(TYPE, file -> file.withFlags(ClassFile.ACC_PUBLIC)
                .withMethodBody("run", type, ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC, code));
        return new Loader().define(bytes);
    }

    private static Object run(ClassDesc gives, Consumer<CodeBuilder> code) throws ReflectiveOperationException {
        return plugin(MethodTypeDesc.of(gives), code).getMethod("run").invoke(null);
    }

    @Test
    void movedClassesExist() {
        for (String now : OldApi.classes().values()) {
            assertDoesNotThrow(() -> Class.forName(now.replace('/', '.'), false, getClass().getClassLoader()));
        }
    }

    @Test
    void renamedConstantsLoad() throws ReflectiveOperationException {
        assertSame(EntityType.ITEM,
                run(ENTITY_TYPE, code -> code.getstatic(ENTITY_TYPE, "DROPPED_ITEM", ENTITY_TYPE).areturn()));
        assertSame(EntityType.ZOMBIE,
                run(ENTITY_TYPE, code -> code.getstatic(ENTITY_TYPE, "ZOMBIE", ENTITY_TYPE).areturn()));
    }

    @Test
    void oldNamesAreFoundWhileRunning() throws ReflectiveOperationException {
        MethodTypeDesc find = MethodTypeDesc.of(PARTICLE, ConstantDescs.CD_String);
        assertSame(Particle.DUST, run(PARTICLE,
                code -> code.ldc("REDSTONE").invokestatic(PARTICLE, "valueOf", find).areturn()));
        MethodTypeDesc any = MethodTypeDesc.of(ConstantDescs.CD_Enum, ConstantDescs.CD_Class, ConstantDescs.CD_String);
        assertSame(EntityType.TNT, run(ConstantDescs.CD_Enum, code -> code.ldc(ENTITY_TYPE).ldc("PRIMED_TNT")
                .invokestatic(ConstantDescs.CD_Enum, "valueOf", any).areturn()));
    }

    @Test
    void materialsLeaveOutTheNumberedOnes() throws ReflectiveOperationException {
        ClassDesc all = MATERIAL.arrayType();
        MethodTypeDesc values = MethodTypeDesc.of(all);
        assertArrayEquals(Arrays.stream(Material.values()).filter(material -> !material.isLegacy()).toArray(),
                (Object[]) run(all, code -> code.invokestatic(MATERIAL, "values", values).areturn()));
        assertArrayEquals(Material.values(), (Object[]) run(all, code -> code
                .getstatic(MATERIAL, "LEGACY_STONE", MATERIAL).pop()
                .invokestatic(MATERIAL, "values", values).areturn()));
    }

    @Test
    void referencesReachMethodsOfTypesThatBecameInterfaces() throws Throwable {
        MethodTypeDesc name = MethodTypeDesc.of(ConstantDescs.CD_String);
        DirectMethodHandleDesc old = MethodHandleDesc.ofMethod(DirectMethodHandleDesc.Kind.VIRTUAL, WORLD, "getName",
                name);
        Object found = run(ConstantDescs.CD_MethodHandle, code -> code.ldc(old).areturn());
        assertEquals(World.class, ((MethodHandle) found).type().parameterType(0));
    }

    @Test
    void movedClassesChangeInSignatures() throws ReflectiveOperationException {
        ClassDesc consumer = ClassDesc.of("org.bukkit.util.Consumer");
        ClassDesc entity = ClassDesc.of("org.bukkit.entity.Entity");
        MethodTypeDesc spawn = MethodTypeDesc.of(entity, ClassDesc.of("org.bukkit.Location"), ConstantDescs.CD_Class,
                consumer);
        Class<?> plugin = plugin(MethodTypeDesc.of(entity, WORLD, consumer), code -> code.aload(0).aconst_null()
                .aconst_null().aload(1).invokeinterface(WORLD, "spawn", spawn).areturn());
        assertDoesNotThrow(() -> plugin.getMethod("run", World.class, Consumer.class));
        assertDoesNotThrow(() -> World.class.getMethod("spawn", Location.class, Class.class, Consumer.class));
    }
}
