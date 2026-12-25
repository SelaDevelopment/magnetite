package dev.magnetite.bridge.vanilla;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityFluidInteraction;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.ai.control.JumpControl;
import net.minecraft.world.entity.ai.control.LookControl;
import net.minecraft.world.entity.ai.control.MoveControl;
import net.minecraft.world.entity.ai.control.StandardLookControl;
import net.minecraft.world.entity.ai.navigation.PathNavigation;
import net.minecraft.world.level.pathfinder.Node;
import net.minecraft.world.level.pathfinder.Path;
import net.minecraft.world.level.pathfinder.PathType;
import net.minecraft.world.phys.Vec3;
import org.jspecify.annotations.Nullable;

/** Carries what a mob of a plugin class asks of its controls to Rust. */
public final class OwnControls {

    private static final PathType[] TYPES = PathType.values();
    // Places in the numbers of a path.
    private static final int REACHED = 1;
    private static final int TARGET = 2;
    private static final int NODES = 5;
    private static final int NODE = 4;

    /** The mob of the server. */
    interface Real {

        /** Returns whom it goes after. That is the known one when it is still the same. */
        @Nullable LivingEntity target(@Nullable LivingEntity known);

        /** Lets it go after an entity. */
        void aim(@Nullable LivingEntity target);

        /** Returns the numbers of the path it walks. */
        int @Nullable [] path();

        /** Returns the numbers of a path to a block without walking it. */
        int @Nullable [] plan(BlockPos to, int reach);

        /** Walks a path. */
        void follow(int[] path, double speed);

        /** Ends the path it walks. */
        void stop();

        /** Looks at a place. */
        void look(Vec3 at, float turn, float tilt);

        /** Walks straight to a place. */
        void steer(Vec3 to, double speed);

        /** Steps forward and to its left without turning. */
        void strafe(float forward, float left);

        /** Jumps. */
        void jump();

        /** Raises its arms or lets them down. */
        void aggressive(boolean on);

        /** Uses the item in a hand. */
        void use(boolean main);

        /** Lets go of the item it uses. */
        void release();

        /** Strikes an entity without asking the plugin class. */
        void strike(Entity target);

        /** Shoots at an entity without asking the plugin class. Returns false when its type cannot. */
        boolean shoot(LivingEntity target, float power);
    }

    /** The fields that only their package sees. */
    private static final class Fields {

        static final VarHandle PATH = find(PathNavigation.class, "path");
        static final VarHandle SPEED = find(PathNavigation.class, "speedModifier");
        static final VarHandle GOAL = find(PathNavigation.class, "targetPos");
        static final VarHandle WALKER = find(PathNavigation.class, "mob");
        static final VarHandle HURT_AT = find(LivingEntity.class, "lastHurtByMobTimestamp");
        static final VarHandle LEFT = find(LivingEntity.class, "useItemRemaining");
        static final VarHandle FLUIDS = find(Entity.class, "fluidInteraction");
        static final VarHandle PREY = find(Mob.class, "target");
        static final VarHandle LOOKS = find(StandardLookControl.class, "lookAtCooldown");
        static final VarHandle TURN = find(StandardLookControl.class, "yMaxRotSpeed");
        static final VarHandle TILT = find(StandardLookControl.class, "xMaxRotAngle");
        static final VarHandle MOVES = find(MoveControl.class, "operation");
        static final VarHandle FORWARD = find(MoveControl.class, "strafeForwards");
        static final VarHandle LEFT_STEP = find(MoveControl.class, "strafeRight");
        static final VarHandle JUMPS = find(JumpControl.class, "jump");

        private static VarHandle find(Class<?> owner, String name) {
            try {
                return MethodHandles.privateLookupIn(owner, MethodHandles.lookup())
                        .unreflectVarHandle(owner.getDeclaredField(name));
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }
    }

    private final Mob mob;
    private final Real real;
    private @Nullable LivingEntity prey;
    private @Nullable Path walked;
    private double speed;
    private boolean stops;
    private boolean aggressive;
    private boolean uses;

    OwnControls(Mob mob, Real real) {
        this.mob = mob;
        this.real = real;
        this.aggressive = mob.isAggressive();
    }

    /** Loads data into the mob that still knows who hurt it afterwards. */
    void keep(Runnable load) {
        LivingEntity by = mob.getLastHurtByMob();
        int at = mob.getLastHurtByMobTimestamp();
        load.run();
        mob.setLastHurtByMob(by);
        Fields.HURT_AT.set(mob, at);
    }

    /** Counts the time the mob uses an item. */
    void count() {
        int left = mob.getUseItemRemainingTicks();
        if (left > 1 && mob.isUsingItem()) {
            Fields.LEFT.set(mob, left - 1);
        }
    }

    /** Brings what the mob goes after up to date. */
    void see() {
        if (prey != null) {
            LiveEntity.refresh(prey);
        }
    }

    /** Lets the mob know what fluids it is in. */
    static void soak(Entity entity) {
        ((EntityFluidInteraction) Fields.FLUIDS.get(entity)).update(entity, true);
    }

    /** Strikes an entity without asking the plugin class. */
    void strike(Entity target) {
        real.strike(target);
    }

    /** Shoots at an entity without asking the plugin class. Returns false when its type cannot. */
    boolean shoot(LivingEntity target, float power) {
        return real.shoot(target, power);
    }

    /** Takes over what Rust changed. */
    void pull() {
        prey = real.target(prey);
        Fields.PREY.set(mob, prey);
        Path path = walked;
        if (path == null || path != mob.getNavigation().getPath()) {
            return;
        }
        int[] now = real.path();
        if (now == null || (now.length - NODES) / NODE != path.getNodeCount()) {
            walked = null;
            Fields.PATH.set(mob.getNavigation(), null);
        } else {
            path.setNextNodeIndex(now[0]);
        }
    }

    /** Hands what the plugin class asked for to Rust. */
    void push() {
        LivingEntity wanted = mob.getTargetUnchecked();
        if (wanted != prey) {
            prey = wanted;
            real.aim(wanted);
        }
        if (mob.isAggressive() != aggressive) {
            aggressive = mob.isAggressive();
            real.aggressive(aggressive);
        }
        if (mob.isUsingItem() != uses) {
            uses = !uses;
            if (uses) {
                real.use(mob.getUsedItemHand() == InteractionHand.MAIN_HAND);
            } else {
                real.release();
            }
        }
        walk();
        look();
        MoveControl<?> move = mob.getMoveControl();
        if (move.hasWanted()) {
            real.steer(new Vec3(move.getWantedX(), move.getWantedY(), move.getWantedZ()), move.getSpeedModifier());
            move.setWait();
        } else if (((Enum<?>) Fields.MOVES.get(move)).name().equals("STRAFE")) {
            real.strafe((float) Fields.FORWARD.get(move), (float) Fields.LEFT_STEP.get(move));
            move.setWait();
        }
        JumpControl jump = mob.getJumpControl();
        if ((boolean) Fields.JUMPS.get(jump)) {
            Fields.JUMPS.set(jump, false);
            real.jump();
        }
    }

    private void walk() {
        PathNavigation navigation = mob.getNavigation();
        if (Fields.WALKER.get(navigation) != mob) {
            return;
        }
        Path path = navigation.getPath();
        double pace = (double) Fields.SPEED.get(navigation);
        if (path == null) {
            if (stops || walked != null) {
                real.stop();
            }
            walked = null;
        } else if (path != walked || pace != speed) {
            real.follow(numbers(path), pace);
            walked = path;
        }
        stops = false;
        speed = pace;
    }

    private void look() {
        LookControl look = mob.getLookControl();
        Vec3 at = look.isLookingAtTarget() ? look.getWantedPosition() : null;
        if (at == null) {
            return;
        }
        if (look instanceof StandardLookControl) {
            real.look(at, (float) Fields.TURN.get(look), (float) Fields.TILT.get(look));
            Fields.LOOKS.set(look, 0);
        } else {
            real.look(at, mob.getHeadRotSpeed(), mob.getMaxHeadXRot());
        }
    }

    private static int[] numbers(Path path) {
        int[] out = new int[NODES + path.getNodeCount() * NODE];
        out[0] = path.getNextNodeIndex();
        out[REACHED] = path.canReach() ? 1 : 0;
        place(out, TARGET, path.getTarget().getX(), path.getTarget().getY(), path.getTarget().getZ());
        for (int i = 0; i < path.getNodeCount(); i++) {
            Node node = path.getNode(i);
            int at = NODES + i * NODE;
            place(out, at, node.x, node.y, node.z);
            out[at + 3] = node.type.ordinal();
        }
        return out;
    }

    private static void place(int[] out, int at, int x, int y, int z) {
        out[at] = x;
        out[at + 1] = y;
        out[at + 2] = z;
    }

    private static Path path(int[] numbers) {
        List<Node> nodes = new ArrayList<>();
        for (int i = NODES; i + NODE <= numbers.length; i += NODE) {
            Node node = new Node(numbers[i], numbers[i + 1], numbers[i + 2]);
            int type = numbers[i + 3];
            node.type = type >= 0 && type < TYPES.length ? TYPES[type] : PathType.WALKABLE;
            nodes.add(node);
        }
        return new Path(nodes, new BlockPos(numbers[TARGET], numbers[TARGET + 1], numbers[TARGET + 2]),
                numbers[REACHED] != 0);
    }

    private @Nullable Path plan(PathNavigation navigation, Set<BlockPos> to, int reach) {
        Path current = navigation.getPath();
        if (current != null && !current.isDone() && to.contains((BlockPos) Fields.GOAL.get(navigation))) {
            return current;
        }
        Path best = null;
        for (BlockPos goal : to) {
            int[] numbers = real.plan(goal, reach);
            Path found = numbers == null ? null : path(numbers);
            if (found != null && (best == null || found.canReach() && !best.canReach()
                    || found.canReach() == best.canReach() && found.getDistToTarget() < best.getDistToTarget())) {
                best = found;
            }
        }
        if (best != null) {
            Fields.GOAL.set(navigation, best.getTarget());
        }
        return best;
    }

    private static @Nullable OwnControls of(PathNavigation navigation) {
        OwnEntities.Own own = OwnEntities.of((Mob) Fields.WALKER.get(navigation));
        return own == null ? null : own.controls();
    }

    /** Tells whether Rust plans the ways of a mob. */
    public static boolean plans(PathNavigation navigation) {
        return of(navigation) != null;
    }

    /** Plans a way in Rust. */
    public static @Nullable Path plan(PathNavigation navigation, Set<BlockPos> to, int around, boolean above,
            int reach, float most) {
        OwnControls controls = of(navigation);
        return controls == null ? null : controls.plan(navigation, to, reach);
    }

    /** Notes that a mob ends its path. */
    public static void stops(PathNavigation navigation) {
        OwnControls controls = of(navigation);
        if (controls != null) {
            controls.stops = true;
        }
    }
}
