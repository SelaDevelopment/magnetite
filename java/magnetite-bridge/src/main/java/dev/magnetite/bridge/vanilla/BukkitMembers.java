package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Label;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import net.minecraft.world.entity.Entity;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.jspecify.annotations.Nullable;

/** Adds what leads from Minecraft entities and blocks to Bukkit. */
final class BukkitMembers {

    private static final String ENTITY = "net/minecraft/world/entity/Entity";
    private static final String STATE = "net/minecraft/world/level/block/state/BlockState";
    private static final String STATE_BASE = "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase";
    private static final String SERVER_LEVEL = "net/minecraft/server/level/ServerLevel";
    private static final String FIELD = "bukkitEntity";
    private static final String CHANGED = "handleNeighborChanged";

    private static final ClassDesc ENTITY_TYPE = ClassDesc.ofInternalName(ENTITY);
    private static final ClassDesc STATE_TYPE = ClassDesc.ofInternalName(STATE);
    private static final ClassDesc LEVEL_TYPE = ClassDesc.ofInternalName(SERVER_LEVEL);
    private static final ClassDesc BUKKIT = ClassDesc.of("org.bukkit.craftbukkit.entity.CraftEntity");
    private static final ClassDesc DATA = ClassDesc.of("org.bukkit.craftbukkit.block.data.CraftBlockData");
    private static final ClassDesc MATERIAL = ClassDesc.of("org.bukkit.Material");
    private static final ClassDesc REASON = ClassDesc.of("org.bukkit.event.entity.CreatureSpawnEvent$SpawnReason");
    private static final ClassDesc LIVE = ClassDesc.of("dev.magnetite.bridge.vanilla.LiveEntity");
    private static final ClassDesc OWN = ClassDesc.of("dev.magnetite.bridge.vanilla.OwnEntities");
    private static final ClassDesc BLOCKS = ClassDesc.of("dev.magnetite.bridge.vanilla.Blocks");

    private BukkitMembers() {
    }

    /** The added field. */
    private static final class Fields {

        static final VarHandle BUKKIT_ENTITY;

        static {
            try {
                BUKKIT_ENTITY = MethodHandles.publicLookup().findVarHandle(Entity.class, FIELD, CraftEntity.class);
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    /** Adds the members to the classes before they load. */
    static void add(ClassPatch patch) {
        patch.add(ENTITY, BukkitMembers::entity);
        patch.add(STATE, BukkitMembers::state);
        patch.add(STATE_BASE, BukkitMembers::stateBase);
        patch.add(SERVER_LEVEL, BukkitMembers::level);
    }

    /** Returns the Bukkit entity a Minecraft one belongs to. */
    static @Nullable CraftEntity linked(Entity entity) {
        return (CraftEntity) Fields.BUKKIT_ENTITY.getVolatile(entity);
    }

    /** Joins a Minecraft entity with its Bukkit one. */
    static void link(Entity entity, CraftEntity bukkit) {
        Fields.BUKKIT_ENTITY.setVolatile(entity, bukkit);
    }

    private static byte[] change(byte[] original, ClassTransform change) {
        ClassModel model = ClassFile.of().parse(original);
        return ClassFile.of().transformClass(model, change);
    }

    static byte[] entity(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type
                .withField(FIELD, BUKKIT, ClassFile.ACC_PUBLIC | ClassFile.ACC_TRANSIENT)
                .withMethodBody("getBukkitEntity", MethodTypeDesc.of(BUKKIT), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).invokestatic(LIVE, "bukkit", MethodTypeDesc.of(BUKKIT, ENTITY_TYPE))
                                .areturn())));
    }

    static byte[] state(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> type
                .withMethodBody("asBlockData", MethodTypeDesc.of(DATA), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).invokestatic(BLOCKS, "data", MethodTypeDesc.of(DATA, STATE_TYPE))
                                .areturn())
                .withMethodBody("getBukkitMaterial", MethodTypeDesc.of(MATERIAL),
                        ClassFile.ACC_PUBLIC | ClassFile.ACC_FINAL,
                        code -> code.aload(0)
                                .invokestatic(BLOCKS, "material", MethodTypeDesc.of(MATERIAL, STATE_TYPE))
                                .areturn())));
    }

    // Lets Rust run the neighbor rules of a block in a world of the server.
    static byte[] stateBase(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        MethodTypeDesc tells = MethodTypeDesc.of(ConstantDescs.CD_boolean,
                ClassDesc.of("net.minecraft.world.level.Level"), ClassDesc.of("net.minecraft.core.BlockPos"),
                ClassDesc.of("net.minecraft.world.level.block.Block"));
        CodeTransform first = new CodeTransform() {
            @Override
            public void atStart(CodeBuilder code) {
                Label rest = code.newLabel();
                code.aload(1).aload(2).aload(3).invokestatic(BLOCKS, "tellsRust", tells)
                        .ifeq(rest).return_().labelBinding(rest);
            }

            @Override
            public void accept(CodeBuilder code, CodeElement element) {
                code.with(element);
            }
        };
        return ClassFile.of().transformClass(model,
                ClassTransform.transformingMethodBodies(m -> m.methodName().equalsString(CHANGED), first));
    }

    // Lets the tick of an entity class return when Rust does it.
    static byte[] tick(byte[] original) {
        ClassModel model = ClassPatch.BODIES.parse(original);
        MethodTypeDesc simulated = MethodTypeDesc.of(ConstantDescs.CD_boolean, ENTITY_TYPE);
        CodeTransform first = new CodeTransform() {
            @Override
            public void atStart(CodeBuilder code) {
                Label rest = code.newLabel();
                code.aload(0).invokestatic(OWN, "simulated", simulated)
                        .ifeq(rest).return_().labelBinding(rest);
            }

            @Override
            public void accept(CodeBuilder code, CodeElement element) {
                code.with(element);
            }
        };
        return ClassPatch.BODIES.transformClass(model, ClassTransform.transformingMethodBodies(
                method -> method.methodName().equalsString("tick") && method.methodType().equalsString("()V"), first));
    }

    static byte[] level(byte[] original) {
        return change(original, ClassTransform.endHandler(type -> {
            for (String name : new String[] {"addFreshEntity", "addWithUUID", "tryAddFreshEntityWithPassengers"}) {
                type.withMethodBody(name, MethodTypeDesc.of(ConstantDescs.CD_boolean, ENTITY_TYPE, REASON),
                        ClassFile.ACC_PUBLIC, code -> code.aload(0).aload(1).aload(2).invokestatic(LIVE, "add",
                                MethodTypeDesc.of(ConstantDescs.CD_boolean, LEVEL_TYPE, ENTITY_TYPE, REASON))
                                .ireturn());
            }
            type.withMethodBody("addFreshEntityWithPassengers",
                    MethodTypeDesc.of(ConstantDescs.CD_void, ENTITY_TYPE, REASON), ClassFile.ACC_PUBLIC,
                    code -> code.aload(0).aload(1).aload(2).invokestatic(LIVE, "addAll",
                            MethodTypeDesc.of(ConstantDescs.CD_void, LEVEL_TYPE, ENTITY_TYPE, REASON)).return_());
        }));
    }
}
