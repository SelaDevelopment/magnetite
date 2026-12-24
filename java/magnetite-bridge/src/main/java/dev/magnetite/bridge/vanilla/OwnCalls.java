package dev.magnetite.bridge.vanilla;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.tags.DamageTypeTags;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.monster.CrossbowAttackMob;
import net.minecraft.world.entity.monster.RangedAttackMob;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.component.SwingAnimation;
import net.minecraft.world.phys.Vec3;
import org.jspecify.annotations.Nullable;

/** Runs the methods plugin classes write and does what they ask of the parent class in Rust. */
public final class OwnCalls {

    /** The answer of a guarded method that runs as usual. */
    private static final int USUAL = -1;

    // Methods that failed already.
    private static final Set<String> FAILED = ConcurrentHashMap.newKeySet();

    private static @Nullable Call running;

    private OwnCalls() {
    }

    /** What a method of a plugin class does. */
    @FunctionalInterface
    interface Body<R> {
        R run() throws Throwable;
    }

    /** A running method of a plugin class. */
    private static final class Call {

        private final OwnEntities.Own own;
        private final OwnMethod method;
        private final @Nullable DamageSource source;
        private @Nullable Call outer;
        // The method of the parent class was called.
        private boolean passed;
        private boolean result;
        private Vec3 push = Vec3.ZERO;

        Call(OwnEntities.Own own, OwnMethod method, @Nullable DamageSource source) {
            this.own = own;
            this.method = method;
            this.source = source;
        }

        /** Runs the method. Returns null when it failed. */
        <R> @Nullable R run(Body<R> body) {
            outer = running;
            running = this;
            try {
                return body.run();
            } catch (VirtualMachineError e) {
                throw e;
            } catch (Throwable e) {
                fault(own.entity().getClass(), method.method, e);
                return null;
            } finally {
                running = outer;
            }
        }
    }

    private static void fault(Class<?> type, String method, Throwable e) {
        if (FAILED.add(type.getName() + " " + method)) {
            Logger.getLogger("Magnetite").log(Level.SEVERE, "The method " + method + " of the class "
                    + type.getName() + " failed, so its entity does the usual instead", e);
        }
    }

    /** Runs a method of a class that belongs to an entity. Returns null when it failed. */
    static <R> @Nullable R attempt(Class<?> type, String method, Body<R> body) {
        try {
            return body.run();
        } catch (VirtualMachineError e) {
            throw e;
        } catch (Throwable e) {
            fault(type, method, e);
            return null;
        }
    }

    /** The methods that only their package sees. */
    private static final class Hidden {

        static final MethodHandle USE = find(Mob.class, OwnMethod.USE);
        static final MethodHandle SERVER_AI = find(Mob.class, OwnMethod.SERVER_AI);
        static final MethodHandle MAY_RIDE = find(Entity.class, OwnMethod.MAY_RIDE);
        static final MethodHandle CARRY = find(Entity.class, OwnMethod.CARRY);
        static final MethodHandle AMBIENT_SOUND = find(Mob.class, OwnMethod.AMBIENT_SOUND);
        static final MethodHandle HURT_SOUND = find(LivingEntity.class, OwnMethod.HURT_SOUND);
        static final MethodHandle DEATH_SOUND = find(LivingEntity.class, OwnMethod.DEATH_SOUND);
        static final MethodHandle VOLUME = find(LivingEntity.class, OwnMethod.VOLUME);

        private static MethodHandle find(Class<?> owner, OwnMethod method) {
            try {
                return MethodHandles.privateLookupIn(owner, MethodHandles.lookup()).findVirtual(owner, method.method,
                        MethodType.fromMethodDescriptorString(method.type, owner.getClassLoader()));
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    // The innermost method that runs when it is this one of this entity.
    private static @Nullable Call in(Entity entity, OwnMethod method) {
        Call call = running;
        return call != null && call.method == method && call.own.entity() == entity ? call : null;
    }

    /** Tells whether a method of an entity runs now. */
    static boolean runs(OwnEntities.Own own) {
        for (Call call = running; call != null; call = call.outer) {
            if (call.own == own) {
                return true;
            }
        }
        return false;
    }

    // Notes that a method called its parent.
    private static int passes(Entity entity, OwnMethod method) {
        Call call = in(entity, method);
        if (call == null) {
            return USUAL;
        }
        call.passed = true;
        return 1;
    }

    // Runs a method and tells whether it called its parent. A failed one counts as a call.
    private static boolean passed(OwnEntities.Own own, OwnMethod method, Body<?> body) {
        Call call = new Call(own, method, null);
        Object done = call.run(() -> {
            body.run();
            return call;
        });
        return done == null || call.passed;
    }

    /** Runs what a plugin class does in each tick. */
    static void tick(OwnEntities.Own own) {
        Entity entity = own.entity();
        if (own.writes(OwnMethod.TICK)) {
            passed(own, OwnMethod.TICK, () -> {
                entity.tick();
                return own;
            });
        }
        if (own.writes(OwnMethod.AI_STEP) && entity instanceof LivingEntity living) {
            passed(own, OwnMethod.AI_STEP, () -> {
                living.aiStep();
                return own;
            });
        }
        if (own.writes(OwnMethod.SERVER_AI) && entity instanceof Mob mob) {
            passed(own, OwnMethod.SERVER_AI, () -> {
                Hidden.SERVER_AI.invoke(mob, own.level());
                return own;
            });
        }
    }

    /** Lets a plugin class strike an entity. Returns null when Rust does it. */
    static @Nullable Boolean attack(OwnEntities.Own own, Entity target) {
        if (!(own.entity() instanceof Mob mob)) {
            return null;
        }
        Call call = new Call(own, OwnMethod.ATTACK, null);
        Boolean done = call.run(() -> mob.doHurtTarget(own.level(), target));
        return call.passed ? null : done;
    }

    /** Lets a plugin class shoot at an entity. Returns false when Rust does it. */
    static boolean shoot(OwnEntities.Own own, LivingEntity target, float power) {
        if (!(own.entity() instanceof RangedAttackMob mob)) {
            return false;
        }
        Call call = new Call(own, OwnMethod.SHOOT, null);
        return call.run(() -> {
            mob.performRangedAttack(target, power);
            return call;
        }) != null || call.passed;
    }

    /** Lets a plugin class take a hit. Returns null when Rust does it. */
    static @Nullable Boolean hurt(OwnEntities.Own own, DamageSource source, float amount) {
        if (!own.writes(OwnMethod.HURT)) {
            return spared(own, source) ? Boolean.FALSE : null;
        }
        Call call = new Call(own, OwnMethod.HURT, source);
        Boolean hit = call.run(() -> own.entity().hurtServer(own.level(), source, amount));
        return hit == null && call.passed ? (Boolean) call.result : hit;
    }

    /** Tells whether a plugin class keeps a hit away before anything else. */
    static boolean spared(OwnEntities.Own own, DamageSource source) {
        if (own.writes(OwnMethod.IMMUNE) && own.entity() instanceof LivingEntity living
                && Boolean.TRUE.equals(new Call(own, OwnMethod.IMMUNE, source)
                        .run(() -> living.isInvulnerableTo(own.level(), source)))) {
            return true;
        }
        return own.writes(OwnMethod.INVULNERABLE) && !source.is(DamageTypeTags.BYPASSES_INVULNERABILITY)
                && !source.isCreativePlayer() && Boolean.TRUE.equals(
                        new Call(own, OwnMethod.INVULNERABLE, source).run(own.entity()::isInvulnerable));
    }

    /** Lets a plugin class die. Returns false when Rust does it. */
    static boolean die(OwnEntities.Own own, DamageSource source) {
        if (!(own.entity() instanceof LivingEntity living)) {
            return false;
        }
        Call call = new Call(own, OwnMethod.DIE, source);
        return call.run(() -> {
            living.die(source);
            return call;
        }) != null || call.passed;
    }

    /** Lets a plugin class handle a kill. Returns false when Rust does it. */
    static boolean kill(OwnEntities.Own own) {
        Call call = new Call(own, OwnMethod.KILL, null);
        return call.run(() -> {
            own.entity().kill(own.level());
            return call;
        }) != null || call.passed;
    }

    /** Tells a plugin class that its entity goes. */
    static void remove(OwnEntities.Own own, Entity.RemovalReason reason) {
        passed(own, OwnMethod.REMOVE, () -> {
            own.entity().remove(reason);
            return own;
        });
    }

    /** Lets a plugin class handle a click. Returns null when Rust goes on. */
    static @Nullable InteractionResult click(OwnEntities.Own own, OwnMethod method, Player player,
            InteractionHand hand, Vec3 at) {
        Call call = new Call(own, method, null);
        InteractionResult done = call.run(() -> method == OwnMethod.USE
                ? (InteractionResult) Hidden.USE.invoke((Mob) own.entity(), player, hand)
                : own.entity().interact(player, hand, at));
        return done == null || call.passed && !done.consumesAction() ? null : done;
    }

    /** Tells a plugin class that a player touches it and returns whether it called its parent. */
    static boolean touch(OwnEntities.Own own, Player player) {
        return passed(own, OwnMethod.TOUCH, () -> {
            own.entity().playerTouch(player);
            return own;
        });
    }

    /** Lets a plugin class handle a push by another entity and returns what is left of it. */
    static Vec3 push(OwnEntities.Own own, Entity by, Vec3 push) {
        if (own.writes(OwnMethod.BUMP) && !passed(own, OwnMethod.BUMP, () -> {
            own.entity().push(by);
            return own;
        })) {
            return Vec3.ZERO;
        }
        if (!own.writes(OwnMethod.PUSH) || push.equals(Vec3.ZERO)) {
            return push;
        }
        Call call = new Call(own, OwnMethod.PUSH, null);
        return call.run(() -> {
            own.entity().push(push.x, push.y, push.z);
            return call;
        }) == null ? push : call.push;
    }

    /** Tells whether other entities push a plugin class. */
    static boolean pushable(OwnEntities.Own own) {
        return !Boolean.FALSE.equals(new Call(own, OwnMethod.PUSHABLE, null).run(own.entity()::isPushable));
    }

    /** Tells whether a plugin class gets on an entity. */
    static boolean ride(OwnEntities.Own own, Entity vehicle, boolean force) {
        if (!force && own.writes(OwnMethod.MAY_RIDE) && refuses(own, OwnMethod.MAY_RIDE, Hidden.MAY_RIDE, vehicle)) {
            return false;
        }
        if (!own.writes(OwnMethod.RIDE)) {
            return true;
        }
        Call call = new Call(own, OwnMethod.RIDE, null);
        Boolean done = call.run(() -> own.entity().startRiding(vehicle, force, true));
        return done == null || call.passed && done;
    }

    /** Tells whether a plugin class carries an entity. */
    static boolean carry(OwnEntities.Own own, Entity rider, boolean force) {
        return force || !refuses(own, OwnMethod.CARRY, Hidden.CARRY, rider);
    }

    private static boolean refuses(OwnEntities.Own own, OwnMethod method, MethodHandle asked, Entity other) {
        return Boolean.FALSE.equals(new Call(own, method, null)
                .run(() -> (Boolean) (boolean) asked.invoke(own.entity(), other)));
    }

    /** A sound a plugin class makes. Numbers are NaN when Rust picks them. */
    record Voice(boolean chosen, @Nullable SoundEvent sound, double volume, double pitch) {
    }

    /** Returns the sound of a plugin class. */
    static Voice voice(OwnEntities.Own own, OwnMethod which, @Nullable DamageSource source) {
        LivingEntity living = (LivingEntity) own.entity();
        boolean chosen = false;
        SoundEvent sound = null;
        if (own.writes(which)) {
            SoundEvent[] found = new Call(own, which, source).run(() -> new SoundEvent[] {(SoundEvent) switch (which) {
                case AMBIENT_SOUND -> Hidden.AMBIENT_SOUND.invoke((Mob) living);
                case HURT_SOUND -> Hidden.HURT_SOUND.invoke(living, source);
                default -> Hidden.DEATH_SOUND.invoke(living);
            }});
            chosen = found != null;
            sound = found == null ? null : found[0];
        }
        return new Voice(chosen, sound,
                number(own, OwnMethod.VOLUME, () -> (Float) (float) Hidden.VOLUME.invoke(living)),
                number(own, OwnMethod.PITCH, living::getVoicePitch));
    }

    private static double number(OwnEntities.Own own, OwnMethod method, Body<Float> body) {
        Float found = own.writes(method) ? new Call(own, method, null).run(body) : null;
        return found == null ? Double.NaN : found;
    }

    /** Guards the tick of Minecraft classes. */
    public static int tick(Entity entity) {
        return passes(entity, OwnMethod.TICK);
    }

    /** Guards the movement of Minecraft classes. */
    public static int aiStep(Entity entity) {
        return passes(entity, OwnMethod.AI_STEP);
    }

    /** Guards the thoughts of Minecraft classes. */
    public static int customServerAiStep(Entity entity, ServerLevel level) {
        return passes(entity, OwnMethod.SERVER_AI);
    }

    /** Guards the strikes of Minecraft classes. */
    public static int doHurtTarget(Entity entity, ServerLevel level, Entity target) {
        if (passes(entity, OwnMethod.ATTACK) == USUAL) {
            OwnEntities.Own own = OwnEntities.of(entity);
            if (own == null) {
                return USUAL;
            }
            own.strike(target);
        }
        return 1;
    }

    /** Guards the shots of Minecraft classes. */
    public static int performRangedAttack(Entity entity, LivingEntity target, float power) {
        OwnEntities.Own own = OwnEntities.of(entity);
        // A goal of Java loads the crossbow in Java.
        boolean loaded = entity instanceof CrossbowAttackMob && in(entity, OwnMethod.SHOOT) == null;
        if (own == null || loaded || !own.shoot(target, power)) {
            return USUAL;
        }
        passes(entity, OwnMethod.SHOOT);
        return 1;
    }

    /** Guards the swings of Minecraft classes. */
    public static int swing(Entity entity, InteractionHand hand, SwingAnimation animation, boolean self) {
        OwnEntities.Own own = OwnEntities.of(entity);
        if (own == null) {
            return USUAL;
        }
        own.swing(hand);
        return 1;
    }

    /** Guards the hits of Minecraft classes. */
    public static int hurtServer(Entity entity, ServerLevel level, DamageSource source, float amount) {
        Call call = in(entity, OwnMethod.HURT);
        if (call == null) {
            return USUAL;
        }
        Boolean hit = spared(call.own, source) ? Boolean.FALSE
                : call.own.parent(OwnMethod.HURT, amount, source == call.source ? null : source);
        return answer(call, hit);
    }

    /** Guards the death of Minecraft classes. */
    public static int die(Entity entity, DamageSource source) {
        Call call = in(entity, OwnMethod.DIE);
        if (call != null) {
            return answer(call, call.own.parent(OwnMethod.DIE, 0, source == call.source ? null : source));
        }
        OwnEntities.Own own = OwnEntities.of(entity);
        if (own == null) {
            return USUAL;
        }
        own.end(source);
        return 1;
    }

    /** Guards the kill of Minecraft classes. */
    public static int kill(Entity entity, ServerLevel level) {
        Call call = in(entity, OwnMethod.KILL);
        return call == null ? USUAL : answer(call, call.own.parent(OwnMethod.KILL, 0, null));
    }

    private static int answer(Call call, @Nullable Boolean done) {
        if (done == null) {
            return USUAL;
        }
        call.passed = true;
        call.result = done;
        return done ? 1 : 0;
    }

    /** Guards the clicks on Minecraft classes. */
    public static int interact(Entity entity, Player player, InteractionHand hand, Vec3 at) {
        return passes(entity, OwnMethod.INTERACT);
    }

    /** Guards the use of Minecraft classes. */
    public static int mobInteract(Entity entity, Player player, InteractionHand hand) {
        return passes(entity, OwnMethod.USE);
    }

    /** Guards the touch of Minecraft classes. */
    public static int playerTouch(Entity entity, Player player) {
        return passes(entity, OwnMethod.TOUCH);
    }

    /** Guards the push by an entity of Minecraft classes. */
    public static int push(Entity entity, Entity by) {
        return passes(entity, OwnMethod.BUMP);
    }

    /** Guards the push of Minecraft classes. */
    public static int push(Entity entity, double x, double y, double z) {
        Call call = in(entity, OwnMethod.PUSH);
        if (call == null) {
            return USUAL;
        }
        call.push = call.push.add(x, y, z);
        return 1;
    }

    /** Guards the ride of Minecraft classes. */
    public static int startRiding(Entity entity, Entity vehicle, boolean force, boolean tells) {
        return passes(entity, OwnMethod.RIDE);
    }
}
