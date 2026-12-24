package dev.magnetite.bridge.vanilla;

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
import java.lang.invoke.MethodType;
import java.lang.reflect.Method;
import java.util.Collections;
import java.util.EnumSet;
import java.util.Set;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** The methods of entities that run when a plugin class writes them. */
enum OwnMethod {

    TICK("tick", "()V", 0, true),
    HURT("hurtServer", Types.of("Z", Types.LEVEL, Types.SOURCE, "F"), Asks.HURT, true),
    IMMUNE("isInvulnerableTo", Types.of("Z", Types.LEVEL, Types.SOURCE), Asks.HURT, false),
    INVULNERABLE("isInvulnerable", "()Z", Asks.HURT, false),
    DIE("die", Types.of("V", Types.SOURCE), Asks.DIE, true),
    KILL("kill", Types.of("V", Types.LEVEL), Asks.KILL, true),
    REMOVE("remove", Types.of("V", Types.REASON), Asks.REMOVE, false),
    INTERACT("interact", Types.of(Types.RESULT, Types.PLAYER, Types.HAND, Types.PLACE), Asks.INTERACT, true),
    USE("mobInteract", Types.of(Types.RESULT, Types.PLAYER, Types.HAND), Asks.USE, true),
    TOUCH("playerTouch", Types.of("V", Types.PLAYER), Asks.TOUCH, true),
    BUMP("push", Types.of("V", Types.ENTITY), Asks.PUSH, true),
    PUSH("push", "(DDD)V", Asks.PUSH, true),
    PUSHABLE("isPushable", "()Z", 0, false),
    RIDE("startRiding", Types.of("Z", Types.ENTITY, "Z", "Z"), Asks.RIDE, true),
    MAY_RIDE("canRide", Types.of("Z", Types.ENTITY), Asks.RIDE, false),
    CARRY("canAddPassenger", Types.of("Z", Types.ENTITY), Asks.CARRY, false),
    AMBIENT_SOUND("getAmbientSound", Types.of(Types.SOUND), Asks.VOICE, false),
    HURT_SOUND("getHurtSound", Types.of(Types.SOUND, Types.SOURCE), Asks.VOICE, false),
    DEATH_SOUND("getDeathSound", Types.of(Types.SOUND), Asks.VOICE, false),
    VOLUME("getSoundVolume", "()F", Asks.VOICE, false),
    PITCH("getVoicePitch", "()F", Asks.VOICE, false),
    AI_STEP("aiStep", "()V", 0, true),
    SERVER_AI("customServerAiStep", Types.of("V", Types.LEVEL), 0, true),
    ATTACK("doHurtTarget", Types.of("Z", Types.LEVEL, Types.ENTITY), Asks.ATTACK, true),
    SHOOT("performRangedAttack", Types.of("V", Types.LIVING, "F"), Asks.SHOOT, true),
    SWING("swing", Types.of("Z", Types.HAND, Types.SWING, "Z"), 0, true);

    /** The bits of what Rust asks. */
    static final class Asks {

        static final int HURT = 1;
        static final int DIE = 1 << 1;
        static final int KILL = 1 << 2;
        static final int REMOVE = 1 << 3;
        static final int INTERACT = 1 << 4;
        static final int USE = 1 << 5;
        static final int TOUCH = 1 << 6;
        static final int PUSH = 1 << 7;
        static final int RIDE = 1 << 8;
        static final int CARRY = 1 << 9;
        static final int VOICE = 1 << 10;
        static final int ATTACK = 1 << 11;
        static final int SHOOT = 1 << 12;

        private Asks() {
        }
    }

    private static final class Types {

        static final String LEVEL = "Lnet/minecraft/server/level/ServerLevel;";
        static final String SOURCE = "Lnet/minecraft/world/damagesource/DamageSource;";
        static final String ENTITY = "Lnet/minecraft/world/entity/Entity;";
        static final String LIVING = "Lnet/minecraft/world/entity/LivingEntity;";
        static final String REASON = "Lnet/minecraft/world/entity/Entity$RemovalReason;";
        static final String PLAYER = "Lnet/minecraft/world/entity/player/Player;";
        static final String HAND = "Lnet/minecraft/world/InteractionHand;";
        static final String PLACE = "Lnet/minecraft/world/phys/Vec3;";
        static final String RESULT = "Lnet/minecraft/world/InteractionResult;";
        static final String SWING = "Lnet/minecraft/world/item/component/SwingAnimation;";
        static final String SOUND = "Lnet/minecraft/sounds/SoundEvent;";

        private Types() {
        }

        static String of(String answer, String... parts) {
            return "(" + String.join("", parts) + ")" + answer;
        }
    }

    /** The class that plans the ways of mobs. */
    static final String NAVIGATION = "net/minecraft/world/entity/ai/navigation/PathNavigation";

    private static final String PLAN = "createPath";
    private static final String PLANS = "(Ljava/util/Set;IZIF)Lnet/minecraft/world/level/pathfinder/Path;";
    private static final String MINECRAFT = "net.minecraft.";
    private static final ClassDesc CONTROLS = ClassDesc.of("dev.magnetite.bridge.vanilla.OwnControls");
    private static final ClassDesc CALLS = ClassDesc.of("dev.magnetite.bridge.vanilla.OwnCalls");
    private static final ClassDesc ENTITY = ClassDesc.ofDescriptor(Types.ENTITY);
    private static final ClassDesc PASS = ClassDesc.of("net.minecraft.world.InteractionResult$Pass");

    private static final ClassValue<Set<OwnMethod>> WRITTEN = new ClassValue<>() {
        @Override
        protected Set<OwnMethod> computeValue(Class<?> type) {
            Set<OwnMethod> out = EnumSet.noneOf(OwnMethod.class);
            for (OwnMethod method : values()) {
                Method found = method.find(type);
                if (found != null && !ofGame(found.getDeclaringClass())) {
                    out.add(method);
                }
            }
            return Collections.unmodifiableSet(out);
        }
    };

    /** The name of the method. */
    final String method;
    /** The descriptor of the method. */
    final String type;
    /** The bit of what Rust asks for it. */
    final int ask;
    /** Whether the method of the parent class leaves its work to Rust. */
    final boolean guarded;

    OwnMethod(String method, String type, int ask, boolean guarded) {
        this.method = method;
        this.type = type;
        this.ask = ask;
        this.guarded = guarded;
    }

    /** Tells whether every plugin class needs the guard of the method. */
    boolean always() {
        return this == TICK || this == ATTACK || this == SHOOT || this == SWING;
    }

    /** Tells whether a class is part of the game. */
    static boolean ofGame(Class<?> type) {
        return type.getName().startsWith(MINECRAFT);
    }

    /** Returns the methods a plugin class or a plugin parent of it writes. */
    static Set<OwnMethod> writtenBy(Class<?> type) {
        return WRITTEN.get(type);
    }

    /** Returns the method a class has. */
    @Nullable Method find(Class<?> type) {
        Class<?>[] parts = MethodType.fromMethodDescriptorString(this.type, OwnMethod.class.getClassLoader())
                .parameterArray();
        for (Class<?> at = type; at != null; at = at.getSuperclass()) {
            try {
                return at.getDeclaredMethod(method, parts);
            } catch (NoSuchMethodException e) {
                // The parent may have it.
            } catch (LinkageError e) {
                Logger.getLogger("Magnetite").log(Level.WARNING,
                        "The entity class " + at.getName() + " names a class that is not there", e);
                return null;
            }
        }
        return null;
    }

    /** Lets methods of a Minecraft class leave their work to Rust while a plugin class runs. */
    static byte[] guard(byte[] original, Set<OwnMethod> methods) {
        return change(original, method -> {
            OwnMethod own = of(method, methods);
            return own == null ? null : own.first();
        });
    }

    private static @Nullable OwnMethod of(MethodModel method, Set<OwnMethod> methods) {
        for (OwnMethod own : methods) {
            if (is(method, own.method, own.type)) {
                return own;
            }
        }
        return null;
    }

    // The method asks the helper of the same name first. A negative answer runs it.
    private CodeTransform first() {
        MethodTypeDesc desc = MethodTypeDesc.ofDescriptor(type);
        MethodTypeDesc helper = desc.insertParameterTypes(0, ENTITY).changeReturnType(ConstantDescs.CD_int);
        return before(code -> {
            Label rest = code.newLabel();
            code.aload(0);
            for (int i = 0; i < desc.parameterCount(); i++) {
                code.loadLocal(TypeKind.from(desc.parameterType(i)), code.parameterSlot(i));
            }
            code.invokestatic(CALLS, method, helper).dup().iflt(rest);
            if (desc.returnType().equals(ConstantDescs.CD_boolean)) {
                code.ireturn();
            } else if (desc.returnType().equals(ConstantDescs.CD_void)) {
                code.pop().return_();
            } else {
                code.pop().getstatic(desc.returnType(), "PASS", PASS).areturn();
            }
            code.labelBinding(rest).pop();
        });
    }

    /** Lets Rust plan the ways of mobs with a plugin class. */
    static byte[] navigation(byte[] original) {
        ClassDesc self = ClassDesc.ofInternalName(NAVIGATION);
        MethodTypeDesc plan = MethodTypeDesc.ofDescriptor(PLANS);
        CodeTransform plans = before(code -> {
            Label rest = code.newLabel();
            code.aload(0).invokestatic(CONTROLS, "plans", MethodTypeDesc.of(ConstantDescs.CD_boolean, self))
                    .ifeq(rest).aload(0).aload(1).iload(2).iload(3).iload(4).fload(5)
                    .invokestatic(CONTROLS, "plan", plan.insertParameterTypes(0, self)).areturn()
                    .labelBinding(rest);
        });
        CodeTransform stops = before(code -> code.aload(0)
                .invokestatic(CONTROLS, "stops", MethodTypeDesc.of(ConstantDescs.CD_void, self)));
        return change(original, method -> is(method, PLAN, PLANS) ? plans : is(method, "stop", "()V") ? stops : null);
    }

    private static boolean is(MethodModel method, String name, String type) {
        return method.methodName().equalsString(name) && method.methodType().equalsString(type);
    }

    // Changes the methods that have a change.
    private static byte[] change(byte[] original, Function<MethodModel, @Nullable CodeTransform> changes) {
        ClassTransform change = (type, element) -> {
            CodeTransform own = element instanceof MethodModel method && method.code().isPresent()
                    ? changes.apply(method) : null;
            if (own == null) {
                type.with(element);
            } else {
                type.transformMethod((MethodModel) element, MethodTransform.transformingCode(own));
            }
        };
        return ClassPatch.BODIES.transformClass(ClassPatch.BODIES.parse(original), change);
    }

    private static CodeTransform before(Consumer<CodeBuilder> start) {
        return new CodeTransform() {
            @Override
            public void atStart(CodeBuilder code) {
                start.accept(code);
            }

            @Override
            public void accept(CodeBuilder code, CodeElement element) {
                code.with(element);
            }
        };
    }
}
