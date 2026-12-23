package dev.magnetite.bridge.plugin;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertSame;

import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.constantpool.FieldRefEntry;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.DirectMethodHandleDesc;
import java.lang.constant.MethodHandleDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandle;
import java.util.Arrays;
import java.util.function.Consumer;
import java.util.stream.StreamSupport;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.Particle;
import org.bukkit.World;
import org.bukkit.entity.AbstractCow;
import org.bukkit.entity.Cow;
import org.bukkit.entity.EntityType;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;

/** Runs classes that use names the plugin API no longer has. */
class OldApiTest {

    private static final ClassDesc TYPE = ClassDesc.of("dev.magnetite.bridge.plugin.OldApiPlugin");
    private static final ClassDesc ENTITY_TYPE = ClassDesc.of("org.bukkit.entity.EntityType");
    private static final ClassDesc MATERIAL = ClassDesc.of("org.bukkit.Material");
    private static final ClassDesc PARTICLE = ClassDesc.of("org.bukkit.Particle");
    private static final ClassDesc WORLD = ClassDesc.of("org.bukkit.World");

    private static final class Loader extends ClassLoader {
        private final PluginAge age;

        Loader(PluginAge age) {
            super(OldApiTest.class.getClassLoader());
            this.age = age;
        }

        Class<?> define(byte[] bytes) {
            byte[] now = new ApiRewriter(getParent(), age).rewrite(bytes, this);
            return defineClass(null, now, 0, now.length);
        }
    }

    private static Class<?> plugin(MethodTypeDesc type, Consumer<CodeBuilder> code) {
        return plugin("26.4", type, code);
    }

    private static Class<?> plugin(@Nullable String apiVersion, MethodTypeDesc type, Consumer<CodeBuilder> code) {
        byte[] bytes = ClassFile.of().build(TYPE, file -> file.withFlags(ClassFile.ACC_PUBLIC)
                .withMethodBody("run", type, ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC, code));
        return new Loader(PluginAge.of(apiVersion)).define(bytes);
    }

    private static Object run(ClassDesc gives, Consumer<CodeBuilder> code) throws ReflectiveOperationException {
        return plugin(MethodTypeDesc.of(gives), code).getMethod("run").invoke(null);
    }

    @Test
    void movedClassesExist() {
        for (String now : PluginAge.of(null).classes().values()) {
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
    void namesThatMovedFollowTheApiVersion() throws ReflectiveOperationException {
        ClassDesc cow = ClassDesc.of("org.bukkit.entity.Cow");
        MethodTypeDesc cows = MethodTypeDesc.of(ConstantDescs.CD_Class, cow);
        assertSame(AbstractCow.class, plugin("1.21.4", cows, code -> code.ldc(cow).areturn())
                .getMethod("run", AbstractCow.class).invoke(null, (Object) null));
        assertSame(Cow.class, plugin("1.21.5", cows, code -> code.ldc(cow).areturn())
                .getMethod("run", Cow.class).invoke(null, (Object) null));
        assertEquals("DIAGONAL_UP_RIGHT", pattern("1.20", "DIAGONAL_RIGHT"));
        assertEquals("DIAGONAL_RIGHT", pattern("1.20.5", "DIAGONAL_RIGHT"));
        assertEquals("DIAGONAL_RIGHT", pattern("1.20", "DIAGONAL_RIGHT_MIRROR"));
    }

    // The name a constant has after the class was translated.
    private static String pattern(String apiVersion, String name) {
        ClassDesc pattern = ClassDesc.of("org.bukkit.block.banner.PatternType");
        byte[] bytes = ClassFile.of().build(TYPE, file -> file.withMethodBody("run",
                MethodTypeDesc.of(pattern), ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC,
                code -> code.getstatic(pattern, name, pattern).areturn()));
        ClassLoader api = OldApiTest.class.getClassLoader();
        return StreamSupport.stream(ClassFile.of().parse(new ApiRewriter(api, PluginAge.of(apiVersion))
                        .rewrite(bytes, api)).constantPool().spliterator(), false)
                .filter(FieldRefEntry.class::isInstance).map(entry -> ((FieldRefEntry) entry).name().stringValue())
                .findFirst().orElseThrow();
    }

    @Test
    @SuppressWarnings("removal")
    void pluginsWithoutAnApiVersionNameNumberedMaterials() throws ReflectiveOperationException {
        MethodTypeDesc text = MethodTypeDesc.of(ConstantDescs.CD_String);
        MethodTypeDesc number = MethodTypeDesc.of(ConstantDescs.CD_int);
        MethodTypeDesc byNumber = MethodTypeDesc.of(MATERIAL, ConstantDescs.CD_int);
        assertSame(Material.LEGACY_WOOL, old(MATERIAL, code -> code.getstatic(MATERIAL, "WOOL", MATERIAL).areturn()));
        assertSame(Material.LEGACY_WOOL,
                old(MATERIAL, code -> code.bipush(35).invokestatic(MATERIAL, "getMaterial", byNumber).areturn()));
        assertEquals("WOOL", old(ConstantDescs.CD_String, code -> code.getstatic(MATERIAL, "WOOL", MATERIAL)
                .invokevirtual(MATERIAL, "name", text).areturn()));
        assertEquals(1, old(ConstantDescs.CD_int, code -> code.getstatic(MATERIAL, "STONE", MATERIAL)
                .invokevirtual(MATERIAL, "ordinal", number).ireturn()));
    }

    @Test
    void classesWithCurrentMaterialsKeepThem() throws ReflectiveOperationException {
        assertSame(Material.STONE, old(MATERIAL, code -> code.getstatic(MATERIAL, "RED_WOOL", MATERIAL).pop()
                .getstatic(MATERIAL, "STONE", MATERIAL).areturn()));
        assertSame(Material.STONE, run(MATERIAL, code -> code.getstatic(MATERIAL, "STONE", MATERIAL).areturn()));
    }

    private static Object old(ClassDesc gives, Consumer<CodeBuilder> code) throws ReflectiveOperationException {
        return plugin(null, MethodTypeDesc.of(gives), code).getMethod("run").invoke(null);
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
