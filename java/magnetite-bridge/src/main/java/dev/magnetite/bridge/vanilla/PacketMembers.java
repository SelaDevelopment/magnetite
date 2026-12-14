package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;

/** Adds the constructors plugins use to show entities that exist only in packets. */
final class PacketMembers {

    private static final String PLAYER_INFO = "net/minecraft/network/protocol/game/ClientboundPlayerInfoUpdatePacket";
    private static final String TRACKER = "net/minecraft/server/level/ServerEntity";

    private static final ClassDesc LIST = ConstantDescs.CD_List;
    private static final ClassDesc ENUM_SET = ClassDesc.of("java.util.EnumSet");

    private PacketMembers() {
    }

    /** Adds the constructors to the classes before they load. */
    static void add(ClassPatch patch) {
        patch.add(PLAYER_INFO, PacketMembers::playerInfo);
        patch.add(TRACKER, PacketMembers::tracker);
    }

    /** Adds the constructors that take finished entries to the player list packet. */
    static byte[] playerInfo(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        ClassDesc owner = model.thisClass().asSymbol();
        return ClassFile.of().transformClass(model, ClassTransform.endHandler(type -> type
                .withMethodBody(ConstantDescs.INIT_NAME, constructor(ENUM_SET, LIST), ClassFile.ACC_PUBLIC,
                        code -> code.aload(0)
                                .invokespecial(ConstantDescs.CD_Object, ConstantDescs.INIT_NAME, constructor())
                                .aload(0).aload(1).putfield(owner, "actions", ENUM_SET)
                                .aload(0).aload(2).putfield(owner, "entries", LIST)
                                .return_())
                .withMethodBody(ConstantDescs.INIT_NAME, constructor(ENUM_SET, owner.nested("Entry")),
                        ClassFile.ACC_PUBLIC,
                        code -> code.aload(0).aload(1).aload(2)
                                .invokestatic(LIST, "of", MethodTypeDesc.of(LIST, ConstantDescs.CD_Object), true)
                                .invokespecial(owner, ConstantDescs.INIT_NAME, constructor(ENUM_SET, LIST))
                                .return_())));
    }

    /** Adds the constructor with the set of viewers, which only Rust keeps, to the entity tracker. */
    private static byte[] tracker(byte[] original) {
        ClassModel model = ClassFile.of().parse(original);
        ClassDesc owner = model.thisClass().asSymbol();
        MethodTypeDesc known = constructor(ClassDesc.of("net.minecraft.server.level.ServerLevel"),
                ClassDesc.of("net.minecraft.world.entity.Entity"),
                ClassDesc.of("net.minecraft.world.entity.UpdateInterval"), ConstantDescs.CD_boolean,
                owner.nested("Synchronizer"));
        return ClassFile.of().transformClass(model, ClassTransform.endHandler(type -> type.withMethodBody(
                ConstantDescs.INIT_NAME, known.insertParameterTypes(known.parameterCount(), ConstantDescs.CD_Set),
                ClassFile.ACC_PUBLIC,
                code -> code.aload(0).aload(1).aload(2).aload(3).iload(4).aload(5)
                        .invokespecial(owner, ConstantDescs.INIT_NAME, known).return_())));
    }

    private static MethodTypeDesc constructor(ClassDesc... parameters) {
        return MethodTypeDesc.of(ConstantDescs.CD_void, parameters);
    }
}
