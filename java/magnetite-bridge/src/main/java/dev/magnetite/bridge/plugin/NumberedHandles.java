package dev.magnetite.bridge.plugin;

import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.Opcode;
import java.lang.classfile.TypeKind;
import java.lang.classfile.constantpool.MemberRefEntry;
import java.lang.classfile.instruction.InvokeDynamicInstruction;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDesc;
import java.lang.constant.DirectMethodHandleDesc;
import java.lang.constant.DynamicCallSiteDesc;
import java.lang.constant.MethodHandleDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.reflect.AccessFlag;
import java.util.LinkedHashMap;
import java.util.Map;

/** Translates calls and method references with numbered materials in one plugin class. */
final class NumberedHandles {

    private static final ClassDesc CALLS = ClassDesc.of("dev.magnetite.bridge.plugin.OldCalls");
    private static final String PREFIX = "numberedMaterials";

    private record Bridge(String name, NumberedCalls.Target call, boolean isInterface, MethodTypeDesc type) {
    }

    private final NumberedCalls numbered;
    private final ClassDesc self;
    private final boolean inInterface;
    private final boolean old;
    private final Map<DirectMethodHandleDesc, Bridge> bridges = new LinkedHashMap<>();

    /** Creates the translator of a class whose materials may all be numbered ones. */
    NumberedHandles(NumberedCalls numbered, ClassModel model, boolean old) {
        this.numbered = numbered;
        this.self = model.thisClass().asSymbol();
        this.inInterface = model.flags().has(AccessFlag.INTERFACE);
        this.old = old;
    }

    /** Returns the call a member entry stands for. */
    static NumberedCalls.Target target(Opcode opcode, MemberRefEntry ref) {
        return new NumberedCalls.Target(opcode, ref.owner().asInternalName(), ref.name().stringValue(),
                MethodTypeDesc.ofDescriptor(ref.type().stringValue()));
    }

    /** Tells whether a call names a numbered material. */
    boolean applies(InvokeInstruction call) {
        return numbered.applies(target(call.opcode(), call.method()), old);
    }

    /** Writes a call with its materials translated around the plain one. */
    void write(CodeBuilder code, InvokeInstruction call, Runnable plain) {
        numbered.write(code, target(call.opcode(), call.method()), old, plain);
    }

    /** Writes a lambda whose method references may name numbered materials. */
    void write(CodeBuilder code, InvokeDynamicInstruction call) {
        ConstantDesc[] arguments = call.bootstrapArgs().toArray(ConstantDesc[]::new);
        boolean changed = false;
        for (int i = 0; i < arguments.length; i++) {
            if (arguments[i] instanceof DirectMethodHandleDesc handle) {
                arguments[i] = current(handle);
                changed |= arguments[i] != handle;
            }
        }
        if (changed) {
            code.invokedynamic(DynamicCallSiteDesc.of(call.bootstrapMethod(), call.name().stringValue(),
                    call.typeSymbol(), arguments));
        } else {
            code.with(call);
        }
    }

    private DirectMethodHandleDesc current(DirectMethodHandleDesc handle) {
        Opcode opcode = switch (handle.kind()) {
            case VIRTUAL -> Opcode.INVOKEVIRTUAL;
            case INTERFACE_VIRTUAL -> Opcode.INVOKEINTERFACE;
            case STATIC, INTERFACE_STATIC -> Opcode.INVOKESTATIC;
            default -> null;
        };
        if (opcode == null) {
            return handle;
        }
        String owner = handle.owner().descriptorString();
        NumberedCalls.Target call = new NumberedCalls.Target(opcode, owner.substring(1, owner.length() - 1),
                handle.methodName(), MethodTypeDesc.ofDescriptor(handle.lookupDescriptor()));
        if (!numbered.applies(call, old)) {
            return handle;
        }
        MethodTypeDesc helper = numbered.replacement(call, old);
        if (helper != null) {
            return MethodHandleDesc.ofMethod(DirectMethodHandleDesc.Kind.STATIC, CALLS, call.name(), helper);
        }
        Bridge bridge = bridges.computeIfAbsent(handle, one -> new Bridge(PREFIX + bridges.size(), call,
                handle.isOwnerInterface(), handle.invocationType()));
        return MethodHandleDesc.ofMethod(inInterface ? DirectMethodHandleDesc.Kind.INTERFACE_STATIC
                : DirectMethodHandleDesc.Kind.STATIC, self, bridge.name, bridge.type);
    }

    /** Adds the methods that the changed references lead to. */
    void finish(ClassBuilder type) {
        for (Bridge bridge : bridges.values()) {
            type.withMethodBody(bridge.name, bridge.type,
                    ClassFile.ACC_PRIVATE | ClassFile.ACC_STATIC | ClassFile.ACC_SYNTHETIC, code -> {
                        for (int i = 0; i < bridge.type.parameterCount(); i++) {
                            code.loadLocal(TypeKind.from(bridge.type.parameterType(i)), code.parameterSlot(i));
                        }
                        NumberedCalls.Target call = bridge.call;
                        numbered.write(code, call, old, () -> code.invoke(call.opcode(),
                                ClassDesc.ofInternalName(call.owner()), call.name(), call.type(), bridge.isInterface));
                        code.return_(TypeKind.from(bridge.type.returnType()));
                    });
        }
    }
}
