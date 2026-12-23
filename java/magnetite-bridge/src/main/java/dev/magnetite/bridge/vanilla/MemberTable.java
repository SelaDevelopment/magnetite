package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Label;
import java.lang.classfile.MethodModel;
import java.lang.classfile.MethodTransform;
import java.lang.classfile.TypeKind;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.reflect.AccessFlag;
import java.util.List;
import java.util.Set;

/** Names the members plugins look for and adds them to Minecraft's classes. */
final class MemberTable {

    private static final String MINECRAFT = "net/minecraft/";
    private static final String PACKETS = MINECRAFT + "network/protocol/game/";
    private static final String PAYLOAD = MINECRAFT + "network/protocol/common/custom/DiscardedPayload";
    private static final ClassDesc HELPER = ClassDesc.of("dev.magnetite.bridge.vanilla.PluginMembers");
    private static final ClassDesc ID = ClassDesc.ofInternalName(MINECRAFT + "resources/Identifier");
    private static final ClassDesc BYTES = ClassDesc.ofDescriptor("[B");
    private static final MethodTypeDesc NOTHING = MethodTypeDesc.of(ConstantDescs.CD_void);

    private static final Set<String> HURTS = Set.of("hurt", "hurtOrSimulate", "hurtServer");

    /** One class and the methods that PluginMembers answers for it. */
    private record Row(String owner, List<String> methods) {

        Row(String owner, String... methods) {
            this(MINECRAFT + owner, List.of(methods));
        }
    }

    private static final List<Row> ROWS = List.of(
            new Row("world/Container", "getContents()Ljava/util/List;"),
            new Row("world/entity/player/Inventory", "getArmorContents()Ljava/util/List;"),
            new Row("world/level/LevelAccessor", "getMinecraftWorld()Lnet/minecraft/server/level/ServerLevel;"),
            new Row("server/level/ServerLevel",
                    "getChunkIfLoaded(II)Lnet/minecraft/world/level/chunk/LevelChunk;",
                    "getChunkIfLoaded(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/chunk/LevelChunk;",
                    "getChunkIfLoadedImmediately(II)Lnet/minecraft/world/level/chunk/LevelChunk;",
                    "getChunkIfLoadedImmediately(II)Lnet/minecraft/world/level/chunk/ChunkAccess;",
                    "getBlockStateIfLoaded(Lnet/minecraft/core/BlockPos;)"
                            + "Lnet/minecraft/world/level/block/state/BlockState;",
                    "getFluidIfLoaded(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/material/FluidState;",
                    "getChunkEntities(II)[Lorg/bukkit/entity/Entity;"),
            new Row("server/level/ServerChunkCache", "isChunkLoaded(II)Z"),
            new Row("world/level/chunk/ChunkAccess",
                    "getBlockState(III)Lnet/minecraft/world/level/block/state/BlockState;",
                    "getBlockIfLoaded(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/block/Block;",
                    "getBlockStateIfLoaded(Lnet/minecraft/core/BlockPos;)"
                            + "Lnet/minecraft/world/level/block/state/BlockState;",
                    "getFluidIfLoaded(Lnet/minecraft/core/BlockPos;)Lnet/minecraft/world/level/material/FluidState;",
                    "setBiome(IIILnet/minecraft/core/Holder;)V"),
            new Row("world/level/block/Block",
                    "getExpDrop(Lnet/minecraft/world/level/block/state/BlockState;"
                            + "Lnet/minecraft/server/level/ServerLevel;Lnet/minecraft/core/BlockPos;"
                            + "Lnet/minecraft/world/item/ItemStack;Z)I"),
            new Row("world/level/block/state/BlockState", "is(Lnet/minecraft/world/level/block/Block;)Z"),
            new Row("world/level/gamerules/GameRules",
                    "set(Lnet/minecraft/world/level/gamerules/GameRule;Ljava/lang/Object;"
                            + "Lnet/minecraft/server/level/ServerLevel;)V"),
            new Row("world/item/crafting/RecipeManager",
                    "addRecipe(Lnet/minecraft/world/item/crafting/RecipeHolder;)V"),
            new Row("world/item/ItemStack", "setItem(Lnet/minecraft/world/item/Item;)V"),
            new Row("network/syncher/SynchedEntityData", "packAll()Ljava/util/List;",
                    "markDirty(Lnet/minecraft/network/syncher/EntityDataAccessor;)V"),
            new Row("world/inventory/AbstractContainerMenu",
                    "transferTo(Lnet/minecraft/world/inventory/AbstractContainerMenu;"
                            + "Lorg/bukkit/craftbukkit/entity/CraftHumanEntity;)V"),
            new Row("world/entity/LivingEntity", "startUsingItem(Lnet/minecraft/world/InteractionHand;Z)V"),
            new Row("world/entity/animal/feline/Cat", "setInSittingPose(ZZ)V"),
            new Row("world/entity/animal/wolf/Wolf", "setInSittingPose(ZZ)V"),
            new Row("world/entity/animal/parrot/Parrot", "setInSittingPose(ZZ)V"),
            new Row("world/entity/animal/fox/Fox", "setSitting(ZZ)V"));

    private MemberTable() {
    }

    /** Adds the members to the classes before they load. */
    static void add(ClassPatch patch) {
        for (Row row : ROWS) {
            patch.add(row.owner, original -> ClassPatch.append(original,
                    type -> row.methods.forEach(method -> forward(type, row.owner, method))));
        }
        patch.add(MINECRAFT + "world/item/crafting/Ingredient", original -> ClassPatch.append(original, type -> {
            MethodTypeDesc desc = MethodTypeDesc.of(
                    ClassDesc.ofInternalName(MINECRAFT + "world/item/crafting/Ingredient"), ConstantDescs.CD_List);
            type.withMethodBody("ofStacks", desc, ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC,
                    code -> code.aload(0).invokestatic(HELPER, "ofStacks", desc).areturn());
        }));
        patch.add(MINECRAFT + "world/entity/item/PrimedTnt", original -> ClassPatch.append(original,
                type -> type.withField("projectileSource",
                        ClassDesc.of("org.bukkit.projectiles.ProjectileSource"), ClassFile.ACC_PUBLIC)));
        patch.add(MINECRAFT + "world/Container", MemberTable::viewers);
        bukkit(patch, "world/entity/LivingEntity", "CraftLivingEntity");
        bukkit(patch, "world/entity/player/Player", "CraftHumanEntity");
        patch.add(MINECRAFT + "world/damagesource/DamageSource", MemberTable::damage);
        patch.add(PACKETS + "ClientboundSectionBlocksUpdatePacket", MemberTable::blocks);
        patch.add(PACKETS + "ClientboundSetPlayerTeamPacket", MemberTable::team);
        patch.add(PACKETS + "ClientboundLevelChunkWithLightPacket", MemberTable::chunk);
        patch.add(PAYLOAD, MemberTable::payload);
        patch.add(MINECRAFT + "world/entity/Entity", MemberTable::hurt);
        patch.add(MINECRAFT + "world/entity/LivingEntity", MemberTable::hurt);
        patch.add(MINECRAFT + "world/entity/player/Player", MemberTable::hurt);
    }

    // Containers of plugins override these to know who looks at them.
    private static byte[] viewers(byte[] original) {
        MethodTypeDesc desc = MethodTypeDesc.of(ConstantDescs.CD_void,
                ClassDesc.of("org.bukkit.craftbukkit.entity.CraftHumanEntity"));
        return ClassPatch.append(original, type -> type
                .withMethodBody("onOpen", desc, ClassFile.ACC_PUBLIC, CodeBuilder::return_)
                .withMethodBody("onClose", desc, ClassFile.ACC_PUBLIC, CodeBuilder::return_));
    }

    // Plugins link against the class each entity returns.
    private static void bukkit(ClassPatch patch, String owner, String name) {
        ClassDesc entity = ClassDesc.ofInternalName(MINECRAFT + "world/entity/Entity");
        ClassDesc known = ClassDesc.of("org.bukkit.craftbukkit.entity.CraftEntity");
        ClassDesc wanted = ClassDesc.of("org.bukkit.craftbukkit.entity." + name);
        patch.add(MINECRAFT + owner, original -> ClassPatch.append(original, type -> type.withMethodBody(
                "getBukkitEntity", MethodTypeDesc.of(wanted), ClassFile.ACC_PUBLIC,
                code -> code.aload(0).invokevirtual(entity, "getBukkitEntity", MethodTypeDesc.of(known))
                        .checkcast(wanted).areturn())));
    }

    // The method passes its object and arguments to the helper of the same name.
    private static void forward(ClassBuilder type, String owner, String method) {
        int split = method.indexOf('(');
        String name = method.substring(0, split);
        MethodTypeDesc desc = MethodTypeDesc.ofDescriptor(method.substring(split));
        MethodTypeDesc helper = desc.insertParameterTypes(0, ClassDesc.ofInternalName(owner));
        // The compiler cannot tell two helpers apart by what they return.
        MethodTypeDesc found = name.equals("getChunkIfLoadedImmediately")
                ? helper.changeReturnType(ClassDesc.ofInternalName(MINECRAFT + "world/level/chunk/LevelChunk"))
                : helper;
        type.withMethodBody(name, desc, ClassFile.ACC_PUBLIC, code -> {
            code.aload(0);
            for (int i = 0; i < desc.parameterCount(); i++) {
                code.loadLocal(TypeKind.from(desc.parameterType(i)), code.parameterSlot(i));
            }
            code.invokestatic(HELPER, name, found).return_(TypeKind.from(desc.returnType()));
        });
    }

    private static byte[] damage(byte[] original) {
        ClassDesc source = ClassDesc.ofInternalName(MINECRAFT + "world/damagesource/DamageSource");
        ClassDesc cause = ClassDesc.of("org.bukkit.event.entity.EntityDamageEvent$DamageCause");
        return ClassPatch.append(original, type -> type
                .withField("knownCause", cause, ClassFile.ACC_PUBLIC)
                .withMethodBody("knownCause", MethodTypeDesc.of(cause), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).getfield(source, "knownCause", cause).areturn())
                .withMethodBody("knownCause", MethodTypeDesc.of(source, cause), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).invokestatic(HELPER, "copy", MethodTypeDesc.of(source, source)).dup()
                                .aload(1).putfield(source, "knownCause", cause).areturn()));
    }

    private static byte[] blocks(byte[] original) {
        ClassDesc packet = ClassDesc.ofInternalName(PACKETS + "ClientboundSectionBlocksUpdatePacket");
        ClassDesc section = ClassDesc.ofInternalName(MINECRAFT + "core/SectionPos");
        ClassDesc set = ClassDesc.of("it.unimi.dsi.fastutil.shorts.ShortSet");
        ClassDesc states = ClassDesc.ofInternalName(MINECRAFT + "world/level/block/state/BlockState").arrayType();
        return ClassPatch.append(original, type -> type.withMethodBody(ConstantDescs.INIT_NAME,
                MethodTypeDesc.of(ConstantDescs.CD_void, section, set, states), ClassFile.ACC_PUBLIC,
                code -> object(code).aload(0).aload(1).putfield(packet, "sectionPos", section)
                        .aload(0).aload(2)
                        .invokeinterface(set, "toShortArray", MethodTypeDesc.ofDescriptor("()[S"))
                        .putfield(packet, "positions", ClassDesc.ofDescriptor("[S"))
                        .aload(0).aload(3).putfield(packet, "states", states).return_()));
    }

    private static CodeBuilder object(CodeBuilder code) {
        return code.aload(0).invokespecial(ConstantDescs.CD_Object, ConstantDescs.INIT_NAME, NOTHING);
    }

    private static byte[] team(byte[] original) {
        ClassDesc packet = ClassDesc.ofInternalName(PACKETS + "ClientboundSetPlayerTeamPacket");
        ClassDesc team = ClassDesc.ofInternalName(MINECRAFT + "world/scores/PlayerTeam");
        ClassDesc action = ClassDesc.ofInternalName(PACKETS + "ClientboundSetPlayerTeamPacket$Action");
        ClassDesc optional = ClassDesc.of("java.util.Optional");
        return ClassPatch.append(original, type -> type.withMethodBody("createMultiplePlayerPacket",
                MethodTypeDesc.of(packet, team, ConstantDescs.CD_Collection, action),
                ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC,
                code -> code.new_(packet).dup().aload(0)
                        .invokevirtual(team, "getName", MethodTypeDesc.of(ConstantDescs.CD_String))
                        .aload(2).invokestatic(HELPER, "method", MethodTypeDesc.of(ConstantDescs.CD_int, action))
                        .invokestatic(optional, "empty", MethodTypeDesc.of(optional)).aload(1)
                        .invokespecial(packet, ConstantDescs.INIT_NAME, MethodTypeDesc.of(ConstantDescs.CD_void,
                                ConstantDescs.CD_String, ConstantDescs.CD_int, optional,
                                ConstantDescs.CD_Collection)).areturn()));
    }

    private static byte[] chunk(byte[] original) {
        ClassDesc packet = ClassDesc.ofInternalName(PACKETS + "ClientboundLevelChunkWithLightPacket");
        ClassDesc light = ClassDesc.ofInternalName(MINECRAFT + "world/level/lighting/LevelLightEngine");
        ClassDesc chunk = ClassDesc.ofInternalName(MINECRAFT + "world/level/chunk/LevelChunk");
        ClassDesc bits = ClassDesc.of("java.util.BitSet");
        MethodTypeDesc made = MethodTypeDesc.of(ConstantDescs.CD_void, chunk, light, bits, bits);
        return ClassPatch.append(original, type -> type.withMethodBody(ConstantDescs.INIT_NAME,
                made.insertParameterTypes(made.parameterCount(), ConstantDescs.CD_boolean), ClassFile.ACC_PUBLIC,
                code -> code.aload(0).aload(1).aload(2).aload(3).aload(4)
                        .invokespecial(packet, ConstantDescs.INIT_NAME, made).return_()));
    }

    // Lets Rust damage the entities of the server.
    private static byte[] hurt(byte[] original) {
        ClassDesc entity = ClassDesc.ofInternalName(MINECRAFT + "world/entity/Entity");
        ClassDesc source = ClassDesc.ofInternalName(MINECRAFT + "world/damagesource/DamageSource");
        ClassDesc live = ClassDesc.of("dev.magnetite.bridge.vanilla.LiveEntity");
        MethodTypeDesc hurts = MethodTypeDesc.of(ConstantDescs.CD_int, entity, source, ConstantDescs.CD_float);
        ClassTransform change = (type, element) -> {
            if (!(element instanceof MethodModel method) || !HURTS.contains(method.methodName().stringValue())
                    || method.flags().has(AccessFlag.ABSTRACT)) {
                type.with(element);
                return;
            }
            int last = method.methodTypeSymbol().parameterCount();
            boolean answers = method.methodTypeSymbol().returnType().equals(ConstantDescs.CD_boolean);
            type.transformMethod(method, MethodTransform.transformingCode(new CodeTransform() {
                @Override
                public void atStart(CodeBuilder code) {
                    Label rest = code.newLabel();
                    code.aload(0).aload(last - 1).fload(last).invokestatic(live, "hurt", hurts)
                            .istore(last + 1).iload(last + 1).iflt(rest);
                    if (answers) {
                        code.iload(last + 1).ireturn();
                    } else {
                        code.return_();
                    }
                    code.labelBinding(rest);
                }

                @Override
                public void accept(CodeBuilder code, CodeElement element) {
                    code.with(element);
                }
            }));
        };
        return ClassFile.of().transformClass(ClassFile.of().parse(original), change);
    }

    // Keeps the bytes of payloads the server does not know.
    private static byte[] payload(byte[] original) {
        ClassDesc payload = ClassDesc.ofInternalName(PAYLOAD);
        ClassModel model = ClassFile.of().parse(original);
        ClassTransform codec = (type, element) -> {
            if (element instanceof MethodModel method && method.methodName().equalsString("codec")) {
                type.withMethodBody("codec", method.methodTypeSymbol(), method.flags().flagsMask(),
                        code -> code.aload(0).iload(1)
                                .invokestatic(HELPER, "codec", method.methodTypeSymbol()).areturn());
            } else {
                type.with(element);
            }
        };
        ClassTransform more = ClassTransform.endHandler(type -> type.withField("data", BYTES, ClassFile.ACC_PRIVATE)
                .withMethodBody("data", MethodTypeDesc.of(BYTES), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).getfield(payload, "data", BYTES).areturn())
                .withMethodBody(ConstantDescs.INIT_NAME, MethodTypeDesc.of(ConstantDescs.CD_void, ID, BYTES),
                        ClassFile.ACC_PUBLIC, code -> code.aload(0).aload(1)
                                .invokespecial(payload, ConstantDescs.INIT_NAME,
                                        MethodTypeDesc.of(ConstantDescs.CD_void, ID))
                                .aload(0).aload(2).putfield(payload, "data", BYTES).return_()));
        return ClassFile.of().transformClass(model, codec.andThen(more));
    }
}
