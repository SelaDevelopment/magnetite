package dev.magnetite.bridge.world;

import static java.lang.constant.ConstantDescs.CD_Object;
import static java.lang.constant.ConstantDescs.CD_int;
import static java.lang.constant.ConstantDescs.INIT_NAME;

import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.TypeKind;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.block.data.BlockData;
import org.bukkit.craftbukkit.block.data.CraftBlockData;

/** Makes one CraftBlockData class per block data interface, since a proxy cannot extend a class. */
final class BlockDataClasses {

    private static final ClassDesc PARENT = CraftBlockData.class.describeConstable().orElseThrow();
    private static final ClassDesc OBJECTS = CD_Object.arrayType();
    private static final MethodTypeDesc CREATE = MethodTypeDesc.of(ConstantDescs.CD_void,
            InvocationHandler.class.describeConstable().orElseThrow(), Method[].class.describeConstable().orElseThrow());
    private static final MethodTypeDesc RUN = MethodTypeDesc.of(CD_Object, CD_int, OBJECTS);
    private static final String PACKAGE = BlockData.class.getPackageName() + ".";

    // The constructor of a made class and the methods it numbers.
    private record Maker(Constructor<?> constructor, Method[] methods) {
    }

    private static final Map<Class<?>, Maker> MAKERS = new ConcurrentHashMap<>();

    private BlockDataClasses() {
    }

    /** Makes block data of an interface that answers through a handler. */
    static BlockData make(Class<? extends BlockData> shape, InvocationHandler handler) {
        Maker maker = MAKERS.computeIfAbsent(shape, BlockDataClasses::maker);
        try {
            return (BlockData) maker.constructor.newInstance(handler, maker.methods);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make a " + shape.getName(), e);
        }
    }

    private static Maker maker(Class<?> shape) {
        Method[] methods = methods(shape);
        String name = CraftBlockData.class.getName() + "$" + shape.getName().replace(PACKAGE, "").replace('.', '$');
        byte[] bytes = ClassFile.of().build(ClassDesc.of(name), type -> {
            type.withFlags(ClassFile.ACC_PUBLIC | ClassFile.ACC_FINAL | ClassFile.ACC_SYNTHETIC)
                    .withSuperclass(PARENT)
                    .withInterfaceSymbols(shape.describeConstable().orElseThrow())
                    .withMethodBody(INIT_NAME, CREATE, ClassFile.ACC_PUBLIC,
                            code -> code.aload(0).aload(1).aload(2).invokespecial(PARENT, INIT_NAME, CREATE).return_());
            for (int i = 0; i < methods.length; i++) {
                int number = i;
                type.withMethodBody(methods[i].getName(), describe(methods[i]), ClassFile.ACC_PUBLIC,
                        code -> call(code, number, methods[number]));
            }
        });
        try {
            Class<?> made = MethodHandles.privateLookupIn(CraftBlockData.class, MethodHandles.lookup())
                    .defineClass(bytes);
            return new Maker(made.getConstructor(InvocationHandler.class, Method[].class), methods);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make the class of " + shape.getName(), e);
        }
    }

    // The methods without a body and the ones every object has, each signature once.
    private static Method[] methods(Class<?> shape) {
        Map<String, Method> found = new LinkedHashMap<>();
        for (Method m : shape.getMethods()) {
            if (Modifier.isAbstract(m.getModifiers())) {
                found.putIfAbsent(m.getName() + describe(m).descriptorString(), m);
            }
        }
        for (Method m : Object.class.getMethods()) {
            if (List.of("equals", "hashCode", "toString").contains(m.getName())) {
                found.putIfAbsent(m.getName() + describe(m).descriptorString(), m);
            }
        }
        return found.values().toArray(Method[]::new);
    }

    private static MethodTypeDesc describe(Method m) {
        return MethodType.methodType(m.getReturnType(), m.getParameterTypes()).describeConstable().orElseThrow();
    }

    // Boxes the arguments, runs the numbered method and unboxes what it returns.
    private static void call(CodeBuilder code, int number, Method method) {
        Class<?>[] types = method.getParameterTypes();
        code.aload(0).loadConstant(number).loadConstant(types.length).anewarray(CD_Object);
        for (int i = 0; i < types.length; i++) {
            code.dup().loadConstant(i).loadLocal(TypeKind.from(types[i]), code.parameterSlot(i));
            if (types[i].isPrimitive()) {
                ClassDesc box = box(types[i]);
                code.invokestatic(box, "valueOf", MethodTypeDesc.of(box, types[i].describeConstable().orElseThrow()));
            }
            code.aastore();
        }
        code.invokevirtual(PARENT, "run", RUN);
        Class<?> returns = method.getReturnType();
        if (returns == void.class) {
            code.pop().return_();
        } else if (returns.isPrimitive()) {
            ClassDesc box = box(returns);
            code.checkcast(box).invokevirtual(box, returns.getName() + "Value",
                    MethodTypeDesc.of(returns.describeConstable().orElseThrow()));
            code.return_(TypeKind.from(returns));
        } else {
            code.checkcast(returns.describeConstable().orElseThrow()).areturn();
        }
    }

    private static ClassDesc box(Class<?> primitive) {
        return MethodType.methodType(primitive).wrap().returnType().describeConstable().orElseThrow();
    }
}
