package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.entity.EntityApis;
import dev.magnetite.bridge.server.MagnetiteServer;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Logger;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.ExperienceOrb;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.item.ItemEntity;
import net.minecraft.world.entity.projectile.arrow.AbstractArrow;
import net.minecraft.world.level.entity.EntityInLevelCallback;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.craftbukkit.entity.CraftEntity;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.bukkit.entity.Player;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** Runs the entity classes that plugins write. */
public final class OwnEntities {

    private static final Map<Integer, Own> LIVE = new ConcurrentHashMap<>();
    // Methods of Minecraft classes that leave their work to Rust.
    private static final Map<String, Set<OwnMethod>> GUARDED = new ConcurrentHashMap<>();
    private static final ClassValue<Set<OwnMethod>> RUNS = new ClassValue<>() {
        @Override
        protected Set<OwnMethod> computeValue(Class<?> type) {
            return runnable(type);
        }
    };

    private static volatile boolean asked;

    private OwnEntities() {
    }

    /** The entity of the server behind a plugin class. */
    interface Body {

        /** Tells whether the entity is still in the world it joined. */
        boolean present();

        /** Tells whether the entity ticks now. */
        boolean ticks();

        /** Returns the place. */
        Location place();

        /** Returns the velocity. */
        Vector speed();

        /** Returns the health. */
        double health();

        /** Puts the entity at a place. */
        void move(Location to);

        /** Sets the velocity. */
        void push(Vector speed);

        /** Sets the health. */
        void heal(double health);

        /** Lets other entities push it or not. */
        void collide(boolean on);

        /** Tells whether it stands on the ground. */
        boolean grounded();

        /** Tells whether it is in water or lava. */
        boolean wet();

        /** Swings a hand. */
        void swing(boolean main);

        /** Ends its life without asking the plugin class. */
        void end(DamageSource source);

        /** Tells the server that the plugin class is gone. */
        void forget();

        /** Does what the parent class does. Returns null when it cannot now. */
        @Nullable Boolean parent(int what, double amount, @Nullable DamageSource source);

        /** Returns the players that touch it. */
        List<net.minecraft.world.entity.player.Player> near();
    }

    private record Joined(CraftEntity bukkit, World world) implements Body {

        @Override
        public boolean present() {
            return bukkit.isInWorld() && bukkit.getWorld() == world;
        }

        @Override
        public boolean ticks() {
            return bukkit.isTicking() && !Bukkit.getServerTickManager().isFrozen(bukkit);
        }

        @Override
        public Location place() {
            return bukkit.getLocation();
        }

        @Override
        public Vector speed() {
            return bukkit.getVelocity();
        }

        @Override
        public double health() {
            return bukkit instanceof org.bukkit.entity.LivingEntity living ? living.getHealth() : 0;
        }

        @Override
        public void move(Location to) {
            EntityApis.move(bukkit, to);
        }

        @Override
        public void push(Vector speed) {
            bukkit.setVelocity(speed);
        }

        @Override
        public void heal(double health) {
            if (bukkit instanceof org.bukkit.entity.LivingEntity living) {
                living.setHealth(health);
            }
        }

        @Override
        public void collide(boolean on) {
            if (bukkit instanceof org.bukkit.entity.LivingEntity living) {
                living.setCollidable(on);
            }
        }

        @Override
        public boolean grounded() {
            return bukkit.isOnGround();
        }

        @Override
        public boolean wet() {
            return bukkit.isInWater() || bukkit.isInLava();
        }

        @Override
        public void swing(boolean main) {
            if (bukkit instanceof org.bukkit.entity.LivingEntity living) {
                if (main) {
                    living.swingMainHand();
                } else {
                    living.swingOffHand();
                }
            }
        }

        @Override
        public void end(DamageSource source) {
            EntityApis.end(bukkit, HitSources.bukkit(source, world));
        }

        @Override
        public void forget() {
            if (bukkit.isInWorld()) {
                EntityApis.answers(bukkit, 0);
            }
        }

        @Override
        public @Nullable Boolean parent(int what, double amount, @Nullable DamageSource source) {
            return EntityApis.asParent(bukkit, what, amount,
                    source == null ? null : HitSources.bukkit(source, world));
        }

        @Override
        public List<net.minecraft.world.entity.player.Player> near() {
            List<net.minecraft.world.entity.player.Player> out = new ArrayList<>();
            for (Player player : world.getPlayers()) {
                if (player.getGameMode() != GameMode.SPECTATOR && !player.isDead()
                        && player.getBoundingBox().expand(1, 0.5, 1).overlaps(bukkit.getBoundingBox())) {
                    out.add(((CraftPlayer) player).getHandle());
                }
            }
            return out;
        }
    }

    /** One entity of a plugin class. */
    static final class Own {

        private final Entity entity;
        private final Body body;
        private final Set<OwnMethod> writes;
        private final boolean acts;
        private final @Nullable OwnControls controls;
        private final @Nullable OwnGoals goals;
        private boolean pushable = true;
        // The place and the health came from Rust once.
        private boolean synced;
        private Location place;
        private Vec3 speed = Vec3.ZERO;
        private float health;

        /** Follows an entity whose class writes some methods. */
        <M extends OwnControls.Real & OwnGoals.Real> Own(Entity entity, Body body, Set<OwnMethod> writes,
                @Nullable M real) {
            this.entity = entity;
            this.body = body;
            this.writes = writes;
            this.acts = writes(OwnMethod.TICK) || writes(OwnMethod.AI_STEP) || writes(OwnMethod.SERVER_AI);
            this.place = body.place();
            boolean thinks = real != null && entity instanceof Mob;
            this.controls = thinks ? new OwnControls((Mob) entity, real) : null;
            this.goals = thinks ? new OwnGoals(this, (Mob) entity, real) : null;
        }

        @Nullable OwnControls controls() {
            return controls;
        }

        /** Tells Rust about goals that came or went. */
        void learn() {
            if (goals != null) {
                OwnCalls.attempt(entity.getClass(), "registerGoals", () -> {
                    goals.sync();
                    return true;
                });
            }
        }

        /** Takes over the saved data of the entity without losing what the plugin class changed. */
        void refresh(byte @Nullable [] data) {
            push();
            Runnable load = data == null ? () -> { } : () -> LiveEntity.fill(entity, Tags.read(data));
            if (controls != null && goals != null) {
                goals.keep(() -> controls.keep(load));
            } else {
                load.run();
            }
            pull();
        }

        /** Tells whether the entity is in water or lava. */
        boolean wet() {
            return body.wet();
        }

        /** Brings what a mob goes after up to date. */
        void see() {
            if (controls != null) {
                controls.see();
            }
        }

        /** Swings a hand. */
        void swing(InteractionHand hand) {
            body.swing(hand == InteractionHand.MAIN_HAND);
        }

        /** Strikes an entity as the parent class does. */
        void strike(Entity target) {
            if (controls != null) {
                push();
                controls.strike(target);
                pull();
            }
        }

        /** Shoots at an entity as the parent class does. Returns false when its type cannot. */
        boolean shoot(LivingEntity target, float power) {
            if (controls == null) {
                return false;
            }
            push();
            return controls.shoot(target, power);
        }

        Entity entity() {
            return entity;
        }

        ServerLevel level() {
            return (ServerLevel) entity.level();
        }

        /** Tells whether the plugin class writes a method that can run. */
        boolean writes(OwnMethod method) {
            return writes.contains(method);
        }

        /** Runs one tick and tells whether the entity stays. */
        boolean tick() {
            if (entity.isRemoved()) {
                return false;
            }
            if (!body.present()) {
                leave();
                return false;
            }
            if (!body.ticks()) {
                return true;
            }
            learn();
            push();
            entity.commonTick();
            if (controls != null) {
                controls.count();
            }
            pull();
            if (writes(OwnMethod.PUSHABLE)) {
                boolean now = OwnCalls.pushable(this);
                if (now != pushable) {
                    pushable = now;
                    body.collide(now);
                }
            }
            if (writes(OwnMethod.TOUCH) && !collected()) {
                body.near().forEach(player -> OwnCalls.touch(this, player));
            }
            if (acts) {
                see();
                OwnCalls.tick(this);
            }
            push();
            return !entity.isRemoved();
        }

        // Rust asks about these when a player is about to pick them up.
        private boolean collected() {
            return entity instanceof ItemEntity || entity instanceof ExperienceOrb || entity instanceof AbstractArrow;
        }

        /** Takes over what Rust changed. */
        void pull() {
            place = body.place();
            Vector motion = body.speed();
            entity.setPos(place.getX(), place.getY(), place.getZ());
            entity.setYRot(place.getYaw());
            entity.setXRot(place.getPitch());
            entity.setDeltaMovement(motion.getX(), motion.getY(), motion.getZ());
            speed = entity.getDeltaMovement();
            place = at();
            if (entity instanceof LivingEntity living) {
                living.setHealth((float) body.health());
                health = living.getHealth();
            }
            if (entity.onGround() != body.grounded()) {
                entity.setOnGround(!entity.onGround());
            }
            if (controls != null) {
                controls.pull();
            }
            synced = true;
        }

        private Location at() {
            Vec3 now = entity.position();
            return new Location(place.getWorld(), now.x, now.y, now.z, entity.getYRot(), entity.getXRot());
        }

        /** Hands what the plugin class changed to Rust. */
        void push() {
            if (entity.isRemoved()) {
                return;
            }
            if (controls != null) {
                controls.push();
            }
            if (!synced) {
                return;
            }
            Location now = at();
            if (!now.equals(place)) {
                place = now;
                body.move(now);
            }
            Vec3 motion = entity.getDeltaMovement();
            if (!motion.equals(speed)) {
                speed = motion;
                body.push(new Vector(motion.x, motion.y, motion.z));
            }
            if (entity instanceof LivingEntity living && living.getHealth() != health) {
                health = living.getHealth();
                body.heal(health);
            }
        }

        /** Does what the parent class does while its method runs. */
        @Nullable Boolean parent(OwnMethod method, double amount, @Nullable DamageSource source) {
            push();
            Boolean done = body.parent(method.ask, amount, source);
            pull();
            return done;
        }

        /** Ends the life of the entity. */
        void end(DamageSource source) {
            body.end(source);
        }

        // The real entity is gone already.
        private void leave() {
            body.forget();
            Location last = body.place();
            boolean loaded = last.getWorld() != null && last.isChunkLoaded();
            entity.setLevelCallback(EntityInLevelCallback.NULL);
            entity.setRemoved(loaded ? Entity.RemovalReason.DISCARDED : Entity.RemovalReason.UNLOADED_TO_CHUNK);
        }

        /** Lets the plugin class remove itself. */
        void remove(Entity.RemovalReason reason) {
            if (entity.isRemoved()) {
                return;
            }
            entity.setLevelCallback(EntityInLevelCallback.NULL);
            OwnCalls.remove(this, reason);
            if (!entity.isRemoved()) {
                entity.setRemoved(reason);
            }
        }
    }

    /** Follows an entity of a plugin class that joined its world. */
    static void add(Entity entity, CraftEntity bukkit) {
        if (OwnMethod.ofGame(entity.getClass())) {
            return;
        }
        Set<OwnMethod> writes = RUNS.get(entity.getClass());
        Own own = new Own(entity, new Joined(bukkit, bukkit.getWorld()), writes,
                bukkit instanceof org.bukkit.entity.Mob mob ? new LiveMob(mob) : null);
        follow(own);
        if (ServerThread.isCurrent()) {
            own.learn();
        }
        int asks = writes.stream().mapToInt(method -> method.ask).reduce(0, (a, b) -> a | b);
        if (asks == 0) {
            return;
        }
        if (!asked) {
            asked = true;
            ((MagnetiteServer) Bukkit.getServer()).plugins().updateEventFlags();
        }
        EntityApis.answers(bukkit, asks);
    }

    /** Remembers the entity by its number. */
    static void follow(Own own) {
        LIVE.put(own.entity.getId(), own);
    }

    /** Tells whether Rust asks a plugin class about anything. */
    public static boolean asked() {
        return asked;
    }

    /** Returns the followed entity of a plugin class. */
    static @Nullable Own of(Entity entity) {
        Own own = LIVE.get(entity.getId());
        return own != null && own.entity == entity ? own : null;
    }

    /** Returns the methods a class writes that run without a second simulation. */
    static Set<OwnMethod> runnable(Class<?> type) {
        Class<?> game = type;
        while (!OwnMethod.ofGame(game)) {
            game = game.getSuperclass();
        }
        Set<OwnMethod> out = new HashSet<>(OwnMethod.writtenBy(type));
        List<String> left = new ArrayList<>();
        for (OwnMethod method : OwnMethod.writtenBy(type)) {
            if (method.guarded && !guarded(game, method)) {
                out.remove(method);
                left.add(method.method);
            }
        }
        if (!left.isEmpty()) {
            Logger.getLogger("Magnetite").warning("The methods " + String.join(", ", left) + " of the entity class "
                    + type.getName() + " do not run because its plugin was not there when the server started");
        }
        return Set.copyOf(out);
    }

    // A method without a parent needs no guard.
    private static boolean guarded(Class<?> game, OwnMethod method) {
        Method parent = method.find(game);
        return parent == null || Modifier.isAbstract(parent.getModifiers())
                || GUARDED.getOrDefault(parent.getDeclaringClass().getName(), Set.of()).contains(method);
    }

    /** Runs one tick of every entity. */
    public static void tick() {
        LIVE.values().removeIf(own ->
                Boolean.FALSE.equals(OwnCalls.attempt(own.entity().getClass(), "tick", own::tick)));
    }

    /** Notes the classes whose methods were changed. */
    static void check(ClassPatch patch, Map<String, Set<OwnMethod>> types) {
        types.forEach((type, methods) -> {
            if (patch.defined(type)) {
                GUARDED.put(type.replace('/', '.'), Set.copyOf(methods));
            }
        });
    }

    /** What Rust does after it asked. */
    public enum Answer {
        /** Rust does the usual. */
        USUAL,
        /** The plugin class did it and says no. */
        NO,
        /** The plugin class did it and says yes. */
        YES;

        static Answer of(boolean yes) {
            return yes ? YES : NO;
        }
    }

    /** One question to an entity that runs with the current state. */
    private interface Question<R> {
        R ask(Own own);
    }

    private static <R> R ask(int id, R usual, Question<R> question) {
        Own own = LIVE.get(id);
        if (own == null) {
            return usual;
        }
        own.push();
        own.pull();
        R answer = question.ask(own);
        own.push();
        return answer;
    }

    /** Hurts an entity. */
    public static Answer hurt(int id, org.bukkit.damage.DamageSource source, double amount) {
        return ask(id, Answer.USUAL, own -> {
            Boolean hit = OwnCalls.hurt(own, HitSources.minecraft(source), (float) amount);
            return hit == null ? Answer.USUAL : Answer.of(hit);
        });
    }

    /** Strikes another entity. */
    public static Answer attack(int id, org.bukkit.entity.Entity target) {
        return ask(id, Answer.USUAL, own -> {
            Boolean hit = OwnCalls.attack(own, ((CraftEntity) target).getHandle());
            return hit == null ? Answer.USUAL : Answer.of(hit);
        });
    }

    /** Shoots at another entity. */
    public static Answer shoot(int id, org.bukkit.entity.LivingEntity target, double power) {
        return ask(id, Answer.USUAL, own -> OwnCalls.shoot(own, (LivingEntity) ((CraftEntity) target).getHandle(),
                (float) power) ? Answer.YES : Answer.USUAL);
    }

    /** Ends the life of an entity. */
    public static Answer die(int id, org.bukkit.damage.DamageSource source) {
        return ask(id, Answer.USUAL,
                own -> OwnCalls.die(own, HitSources.minecraft(source)) ? Answer.YES : Answer.USUAL);
    }

    /** Kills an entity. */
    public static Answer kill(int id) {
        return ask(id, Answer.USUAL, own -> OwnCalls.kill(own) ? Answer.YES : Answer.USUAL);
    }

    /** Lets go of an entity that leaves its world. */
    public static Answer remove(int id, boolean died) {
        Own own = LIVE.remove(id);
        if (own != null) {
            own.remove(died ? Entity.RemovalReason.KILLED : Entity.RemovalReason.DISCARDED);
        }
        return Answer.USUAL;
    }

    /** A player clicks an entity. */
    public static Answer click(int id, boolean use, Player player, boolean main, Vector at) {
        return ask(id, Answer.USUAL, own -> {
            InteractionResult done = OwnCalls.click(own, use ? OwnMethod.USE : OwnMethod.INTERACT,
                    ((CraftPlayer) player).getHandle(), main ? InteractionHand.MAIN_HAND : InteractionHand.OFF_HAND,
                    new Vec3(at.getX(), at.getY(), at.getZ()));
            if (done instanceof InteractionResult.Success(var swing, var item)
                    && swing == InteractionResult.SwingSource.SERVER_ONLY) {
                if (main) {
                    player.swingMainHand();
                } else {
                    player.swingOffHand();
                }
            }
            return done == null ? Answer.USUAL : Answer.of(done.consumesAction());
        });
    }

    /** A player is about to pick an entity up. */
    public static Answer touch(int id, Player player) {
        return ask(id, Answer.USUAL, own -> Answer.of(OwnCalls.touch(own, ((CraftPlayer) player).getHandle())));
    }

    /** Another entity pushes an entity. Returns what is left of the push. */
    public static Vector push(int id, org.bukkit.entity.Entity by, Vector push) {
        return ask(id, push, own -> {
            Vec3 left = OwnCalls.push(own, ((CraftEntity) by).getHandle(),
                    new Vec3(push.getX(), push.getY(), push.getZ()));
            return new Vector(left.x, left.y, left.z);
        });
    }

    /** An entity gets on another one or carries it. */
    public static Answer ride(int id, boolean carries, org.bukkit.entity.Entity other, boolean force) {
        return ask(id, Answer.USUAL, own -> {
            Entity with = ((CraftEntity) other).getHandle();
            return Answer.of(carries ? OwnCalls.carry(own, with, force) : OwnCalls.ride(own, with, force));
        });
    }

    /** The sound of an entity as a key with the volume and pitch. */
    public record Voice(boolean chosen, String key, double volume, double pitch) {

        /** The sound Rust picks. */
        static final Voice USUAL = new Voice(false, "", Double.NaN, Double.NaN);
    }

    /** Returns the sound an entity makes from time to time or when it is hurt or dies. */
    public static Voice voice(int id, int which, org.bukkit.damage.@Nullable DamageSource source) {
        OwnMethod method = switch (which) {
            case 0 -> OwnMethod.AMBIENT_SOUND;
            case 1 -> OwnMethod.HURT_SOUND;
            default -> OwnMethod.DEATH_SOUND;
        };
        return ask(id, Voice.USUAL, own -> {
            OwnCalls.Voice found = OwnCalls.voice(own, method, source == null ? null : HitSources.minecraft(source));
            return new Voice(found.chosen(), found.sound() == null ? "" : found.sound().location().toString(),
                    found.volume(), found.pitch());
        });
    }
}
