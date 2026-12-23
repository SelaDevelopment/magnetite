package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassElement;
import java.lang.classfile.ClassModel;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Label;
import java.lang.classfile.MethodModel;
import java.lang.classfile.MethodTransform;
import java.lang.classfile.Opcode;
import java.lang.classfile.TypeKind;
import java.lang.classfile.instruction.FieldInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.util.Map;

/** Lets the entity methods that cannot be overridden answer for the players of the server. */
final class PlayerMembers {

    private static final String ENTITY = "net/minecraft/world/entity/Entity";
    private static final ClassDesc PLAYER = ClassDesc.of("dev.magnetite.bridge.vanilla.LivePlayer");
    // Fields and the methods that answer for them.
    private static final Map<String, String> ASKED = Map.of("position", "position", "blockPosition", "blockPosition",
            "level", "level", "bb", "getBoundingBox", "eyeHeight", "getEyeHeight");
    private static final String RIDERS = "passengers";
    // Final methods and the method of a player that answers.
    private static final Map<String, String> ANSWERED = Map.of("getBoundingBox", "box", "getPassengers", "riders",
            "getBbWidth", "width", "getBbHeight", "height", "getEyeHeight", "eyes");

    private PlayerMembers() {
    }

    /** Adds the changes to the classes before they load. */
    static void add(ClassPatch patch) {
        patch.add(ENTITY, original -> {
            ClassModel model = ClassPatch.BODIES.parse(original);
            return ClassPatch.BODIES.transformClass(model, PlayerMembers::change);
        });
    }

    private static boolean asked(CodeElement element) {
        return element instanceof FieldInstruction read && read.opcode() == Opcode.GETFIELD
                && read.owner().asInternalName().equals(ENTITY)
                && (ASKED.containsKey(read.name().stringValue()) || read.name().equalsString(RIDERS));
    }

    private static void change(ClassBuilder type, ClassElement element) {
        if (!(element instanceof MethodModel method) || method.code().isEmpty()
                || method.methodName().equalsString(ConstantDescs.INIT_NAME)) {
            type.with(element);
            return;
        }
        String name = method.methodName().stringValue();
        boolean plain = method.methodTypeSymbol().parameterCount() == 0;
        String answer = plain ? ANSWERED.get(name) : null;
        // The methods that answer read the fields.
        boolean asks = !(plain && (ANSWERED.containsKey(name) || ASKED.containsValue(name)))
                && method.code().get().elementStream().anyMatch(PlayerMembers::asked);
        if (answer == null && !asks) {
            type.with(element);
            return;
        }
        type.transformMethod(method, MethodTransform.transformingCode(new CodeTransform() {
            @Override
            public void atStart(CodeBuilder code) {
                if (answer != null) {
                    MethodTypeDesc desc = method.methodTypeSymbol();
                    Label rest = code.newLabel();
                    code.aload(0).instanceOf(PLAYER).ifeq(rest).aload(0).checkcast(PLAYER)
                            .invokevirtual(PLAYER, answer, desc).return_(TypeKind.from(desc.returnType()))
                            .labelBinding(rest);
                }
            }

            @Override
            public void accept(CodeBuilder code, CodeElement step) {
                if (!asks || !asked(step)) {
                    code.with(step);
                    return;
                }
                FieldInstruction read = (FieldInstruction) step;
                ClassDesc entity = ClassDesc.ofInternalName(ENTITY);
                if (read.name().equalsString(RIDERS)) {
                    ClassDesc fixed = read.typeSymbol();
                    code.invokevirtual(entity, "getPassengers", MethodTypeDesc.of(ConstantDescs.CD_List))
                            .invokestatic(fixed, "copyOf", MethodTypeDesc.of(fixed, ConstantDescs.CD_Collection));
                } else {
                    code.invokevirtual(entity, ASKED.get(read.name().stringValue()),
                            MethodTypeDesc.of(read.typeSymbol()));
                }
            }
        }));
    }
}
