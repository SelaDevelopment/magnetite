package dev.magnetite.bridge;

import static java.lang.constant.ConstantDescs.CD_Object;
import static java.lang.constant.ConstantDescs.CD_int;
import static java.lang.constant.ConstantDescs.INIT_NAME;

import java.lang.classfile.Annotation;
import java.lang.classfile.AnnotationElement;
import java.lang.classfile.ClassBuilder;
import java.lang.classfile.ClassFile;
import java.lang.classfile.CodeBuilder;
import java.lang.classfile.TypeKind;
import java.lang.classfile.attribute.RuntimeVisibleAnnotationsAttribute;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Consumer;
import org.bukkit.configuration.serialization.DelegateDeserialization;
import org.jspecify.annotations.Nullable;

/** A class made at run time that extends a parent and answers an interface through a handler. */
public final class ShapeClass<P> {

    private static final ClassDesc OBJECTS = CD_Object.arrayType();
    private static final MethodTypeDesc CREATE = MethodTypeDesc.of(ConstantDescs.CD_void,
            describe(InvocationHandler.class), describe(Method[].class));
    private static final MethodTypeDesc RUN = MethodTypeDesc.of(CD_Object, CD_int, OBJECTS);
    private static final Set<String> OF_OBJECT = Set.of("equals", "hashCode", "toString");

    private static final MethodType SPREAD = MethodType.methodType(Object.class, Object.class, Object[].class);
    private static final Map<Written, MethodHandle> DEFAULTS = new ConcurrentHashMap<>();

    /** The body an interface gives a method of a made class. */
    private record Written(Class<?> made, Method method) {
    }

    private final Class<P> parent;
    private final Class<?> type;
    private final @Nullable Constructor<?> constructor;
    private final Method[] methods;

    private ShapeClass(Class<P> parent, Class<?> type, @Nullable Constructor<?> constructor, Method[] methods) {
        this.parent = parent;
        this.type = type;
        this.constructor = constructor;
        this.methods = methods;
    }

    /** Makes the class. The parent needs a constructor for the handler and the methods and a run method. */
    public static <P> ShapeClass<P> of(Class<P> parent, String name, Class<?> shape) {
        return of(parent, parent, name, shape);
    }

    /** Makes the class in the package of a neighbor. */
    public static <P> ShapeClass<P> of(Class<P> parent, Class<?> neighbor, String name, Class<?> shape) {
        Method[] methods = methods(parent, shape);
        ClassDesc superclass = describe(parent);
        DelegateDeserialization saved = parent.getAnnotation(DelegateDeserialization.class);
        byte[] bytes = ClassFile.of().build(ClassDesc.of(name), type -> {
            type.withFlags(ClassFile.ACC_PUBLIC | ClassFile.ACC_FINAL | ClassFile.ACC_SYNTHETIC)
                    .withSuperclass(superclass)
                    .withInterfaceSymbols(describe(shape))
                    .withMethodBody(INIT_NAME, CREATE, ClassFile.ACC_PUBLIC, code -> code.aload(0).aload(1).aload(2)
                            .invokespecial(superclass, INIT_NAME, CREATE).return_());
            if (saved != null) {
                type.with(RuntimeVisibleAnnotationsAttribute.of(Annotation.of(describe(DelegateDeserialization.class),
                        AnnotationElement.ofClass("value", describe(saved.value())))));
            }
            for (int i = 0; i < methods.length; i++) {
                int number = i;
                type.withMethodBody(methods[i].getName(), describe(methods[i]), ClassFile.ACC_PUBLIC,
                        code -> call(code, superclass, number, methods[number]));
            }
        });
        try {
            Class<?> made = MethodHandles.privateLookupIn(neighbor, MethodHandles.lookup()).defineClass(bytes);
            return new ShapeClass<>(parent, made, made.getConstructor(InvocationHandler.class, Method[].class), methods);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make the class " + name, e);
        }
    }

    /** Wraps a written class whose children answer more interfaces. */
    public static <P> ShapeClass<P> root(Class<P> written) {
        return new ShapeClass<>(written, written, null, new Method[0]);
    }

    /** Makes a class below this one that also answers an interface. The handler gets every method. */
    public ShapeClass<P> child(String name, Class<?> shape, Consumer<ClassBuilder> more) {
        Method[] all = below(shape);
        ClassDesc superclass = describe(type);
        byte[] bytes = ClassFile.of().build(ClassDesc.of(name), made -> {
            made.withFlags(ClassFile.ACC_PUBLIC | ClassFile.ACC_SYNTHETIC)
                    .withSuperclass(superclass)
                    .withInterfaceSymbols(describe(shape))
                    .withMethodBody(INIT_NAME, CREATE, ClassFile.ACC_PUBLIC, code -> code.aload(0).aload(1).aload(2)
                            .invokespecial(superclass, INIT_NAME, CREATE).return_());
            more.accept(made);
            for (int i = methods.length; i < all.length; i++) {
                int number = i;
                made.withMethodBody(all[i].getName(), describe(all[i]), ClassFile.ACC_PUBLIC,
                        code -> call(code, superclass, number, all[number]));
            }
        });
        try {
            Class<?> made = MethodHandles.privateLookupIn(type, MethodHandles.lookup()).defineClass(bytes);
            return new ShapeClass<>(parent, made, made.getConstructor(InvocationHandler.class, Method[].class), all);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make the class " + name, e);
        }
    }

    /** Returns the made class. */
    public Class<?> type() {
        return type;
    }

    // The numbers of this class stay valid in every child.
    private Method[] below(Class<?> shape) {
        Map<String, Method> slots = new LinkedHashMap<>();
        for (Method m : methods) {
            slots.put(signature(m), m);
        }
        Set<String> written = new HashSet<>();
        Map<String, Method> found = new LinkedHashMap<>();
        for (Method m : type.getMethods()) {
            if (Modifier.isStatic(m.getModifiers()) || slots.containsKey(signature(m))) {
                continue;
            }
            if (m.isDefault() || Modifier.isAbstract(m.getModifiers())) {
                found.put(signature(m), m);
            } else if (m.getDeclaringClass() != Object.class) {
                written.add(signature(m));
            } else if (OF_OBJECT.contains(m.getName())) {
                found.put(signature(m), m);
            }
        }
        for (Method m : shape.getMethods()) {
            if (Modifier.isStatic(m.getModifiers())) {
                continue;
            }
            Map<String, Method> into = slots.containsKey(signature(m)) ? slots : found;
            into.merge(signature(m), m, ShapeClass::closer);
        }
        found.keySet().removeAll(written);
        slots.putAll(found);
        return slots.values().toArray(Method[]::new);
    }

    // A body wins and then the interface further down.
    private static Method closer(Method known, Method next) {
        if (known.isDefault() != next.isDefault()) {
            return known.isDefault() ? known : next;
        }
        return known.getDeclaringClass().isAssignableFrom(next.getDeclaringClass()) ? next : known;
    }

    /** Makes an object that answers through a handler. */
    public P make(InvocationHandler handler) {
        Constructor<?> maker = constructor;
        if (maker == null) {
            throw new IllegalStateException(type.getName() + " needs a child to make objects");
        }
        try {
            return parent.cast(maker.newInstance(handler, methods));
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("Cannot make a " + maker.getName(), e);
        }
    }

    /** Runs the body the interface gives a method of a made object. */
    public static @Nullable Object invokeDefault(Object self, Method method, Object[] args) throws Throwable {
        MethodHandle body = DEFAULTS.computeIfAbsent(new Written(self.getClass(), method), ShapeClass::body);
        return (Object) body.invokeExact(self, args);
    }

    private static MethodHandle body(Written of) {
        try {
            return MethodHandles.privateLookupIn(of.made, MethodHandles.lookup())
                    .unreflectSpecial(of.method, of.made).asFixedArity()
                    .asSpreader(Object[].class, of.method.getParameterCount()).asType(SPREAD);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException("Cannot run " + of.method, e);
        }
    }

    // The methods nothing implements yet and the ones every object has.
    private static Method[] methods(Class<?> parent, Class<?> shape) {
        Set<String> written = new HashSet<>();
        Map<String, Method> found = new LinkedHashMap<>();
        for (Method m : parent.getMethods()) {
            if (Modifier.isStatic(m.getModifiers())) {
                continue;
            }
            if (Modifier.isAbstract(m.getModifiers())) {
                found.putIfAbsent(signature(m), m);
            } else if (m.getDeclaringClass() != Object.class) {
                written.add(signature(m));
            } else if (OF_OBJECT.contains(m.getName())) {
                found.putIfAbsent(signature(m), m);
            }
        }
        for (Method m : shape.getMethods()) {
            if (Modifier.isAbstract(m.getModifiers())) {
                found.putIfAbsent(signature(m), m);
            }
        }
        found.keySet().removeAll(written);
        return found.values().toArray(Method[]::new);
    }

    private static String signature(Method m) {
        return m.getName() + describe(m).descriptorString();
    }

    private static MethodTypeDesc describe(Method m) {
        return MethodType.methodType(m.getReturnType(), m.getParameterTypes()).describeConstable().orElseThrow();
    }

    private static ClassDesc describe(Class<?> type) {
        return type.describeConstable().orElseThrow();
    }

    // Boxes the arguments, runs the numbered method and unboxes what it returns.
    private static void call(CodeBuilder code, ClassDesc superclass, int number, Method method) {
        Class<?>[] types = method.getParameterTypes();
        code.aload(0).loadConstant(number).loadConstant(types.length).anewarray(CD_Object);
        for (int i = 0; i < types.length; i++) {
            code.dup().loadConstant(i).loadLocal(TypeKind.from(types[i]), code.parameterSlot(i));
            if (types[i].isPrimitive()) {
                ClassDesc box = box(types[i]);
                code.invokestatic(box, "valueOf", MethodTypeDesc.of(box, describe(types[i])));
            }
            code.aastore();
        }
        code.invokevirtual(superclass, "run", RUN);
        Class<?> returns = method.getReturnType();
        if (returns == void.class) {
            code.pop().return_();
        } else if (returns.isPrimitive()) {
            ClassDesc box = box(returns);
            code.checkcast(box).invokevirtual(box, returns.getName() + "Value", MethodTypeDesc.of(describe(returns)));
            code.return_(TypeKind.from(returns));
        } else {
            code.checkcast(describe(returns)).areturn();
        }
    }

    private static ClassDesc box(Class<?> primitive) {
        return describe(MethodType.methodType(primitive).wrap().returnType());
    }
}
