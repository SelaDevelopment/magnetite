package dev.magnetite.bridge.vanilla;

import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassModel;
import java.lang.classfile.ClassTransform;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.CodeElement;
import java.lang.classfile.CodeModel;
import java.lang.classfile.CodeTransform;
import java.lang.classfile.Interfaces;
import java.lang.classfile.Label;
import java.lang.classfile.MethodModel;
import java.lang.classfile.Opcode;
import java.lang.classfile.instruction.FieldInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.stream.Stream;

/** Lets block states work out their shapes and light when something first asks for them. */
public final class BlockCaches {

    /** A block state with a cache that may still be missing. */
    public interface Lazy {
        /** Returns how far the cache is. */
        int cacheStep();

        /** Sets how far the cache is. */
        void cacheStep(int step);

        /** Fills the cache. */
        void fillCache();
    }

    private static final String STATE = "net/minecraft/world/level/block/state/BlockBehaviour$BlockStateBase";
    private static final String INIT = "initCache";
    private static final String STEP = "cacheStep";
    private static final int DONE = 0;
    private static final int RUNNING = 1;
    private static final int MISSING = 2;

    private static final ClassDesc LAZY = ClassDesc.of("dev.magnetite.bridge.vanilla.BlockCaches$Lazy");
    private static final ClassDesc HERE = ClassDesc.of("dev.magnetite.bridge.vanilla.BlockCaches");
    private static final MethodTypeDesc NOTHING = MethodTypeDesc.of(ConstantDescs.CD_void);

    private BlockCaches() {
    }

    /** Adds the change to the class of block states. */
    static void add(ClassPatch patch) {
        patch.add(STATE, BlockCaches::patch);
    }

    /** Fills the cache of a state. The thread that fills it already sees what is there. */
    public static void fill(Lazy state) {
        synchronized (state) {
            if (state.cacheStep() != MISSING) {
                return;
            }
            state.cacheStep(RUNNING);
            boolean filled = false;
            try {
                state.fillCache();
                filled = true;
            } finally {
                state.cacheStep(filled ? DONE : MISSING);
            }
        }
    }

    private static byte[] patch(byte[] original) {
        ClassModel model = ClassPatch.BODIES.parse(original);
        ClassDesc owner = model.thisClass().asSymbol();
        Set<String> cached = new HashSet<>();
        for (MethodModel method : model.methods()) {
            if (method.methodName().equalsString(INIT)) {
                fields(method, Opcode.PUTFIELD).forEach(cached::add);
            }
        }
        ClassTransform change = (builder, element) -> {
            switch (element) {
                case Interfaces up -> builder.withInterfaceSymbols(
                        Stream.concat(up.interfaces().stream().map(i -> i.asSymbol()), Stream.of(LAZY)).toList());
                case MethodModel method when method.methodName().equalsString(INIT) ->
                        builder.withMethod("fillCache", NOTHING, ClassFile.ACC_PUBLIC,
                                made -> method.code().ifPresent(made::with));
                case MethodModel method when !method.methodName().equalsString(ConstantDescs.INIT_NAME)
                        && fields(method, Opcode.GETFIELD).anyMatch(cached::contains) ->
                        builder.transformMethod(method, (made, part) -> {
                            if (part instanceof CodeModel code) {
                                made.transformCode(code, new Ask(owner));
                            } else {
                                made.with(part);
                            }
                        });
                default -> builder.with(element);
            }
        };
        return ClassPatch.BODIES.transformClass(model, change.andThen(ClassTransform.endHandler(type -> {
            type.withField(STEP, ConstantDescs.CD_int, ClassFile.ACC_PRIVATE | ClassFile.ACC_VOLATILE);
            type.withMethodBody(INIT, NOTHING, ClassFile.ACC_PUBLIC, code -> code.aload(0).loadConstant(MISSING)
                    .putfield(owner, STEP, ConstantDescs.CD_int).return_());
            type.withMethodBody(STEP, MethodTypeDesc.of(ConstantDescs.CD_int), ClassFile.ACC_PUBLIC,
                    code -> code.aload(0).getfield(owner, STEP, ConstantDescs.CD_int).ireturn());
            type.withMethodBody(STEP, MethodTypeDesc.of(ConstantDescs.CD_void, ConstantDescs.CD_int),
                    ClassFile.ACC_PUBLIC, code -> code.aload(0).iload(1)
                            .putfield(owner, STEP, ConstantDescs.CD_int).return_());
        })));
    }

    // The own fields a method reads or writes.
    private static Stream<String> fields(MethodModel method, Opcode kind) {
        String owner = method.parent().orElseThrow().thisClass().asInternalName();
        List<CodeElement> code = method.code().map(CodeModel::elementList).orElse(List.of());
        return code.stream().filter(FieldInstruction.class::isInstance).map(FieldInstruction.class::cast)
                .filter(field -> field.opcode() == kind && field.owner().asInternalName().equals(owner))
                .map(field -> field.name().stringValue());
    }

    /** Asks for the cache at the start of a method. */
    private record Ask(ClassDesc owner) implements CodeTransform {

        @Override
        public void atStart(CodeBuilder code) {
            Label there = code.newLabel();
            code.aload(0).getfield(owner, STEP, ConstantDescs.CD_int).ifeq(there).aload(0)
                    .invokestatic(HERE, "fill", MethodTypeDesc.of(ConstantDescs.CD_void, LAZY)).labelBinding(there);
        }

        @Override
        public void accept(CodeBuilder code, CodeElement element) {
            code.with(element);
        }
    }
}
