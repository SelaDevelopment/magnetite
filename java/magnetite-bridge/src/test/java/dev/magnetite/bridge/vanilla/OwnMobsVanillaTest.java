package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.entity.ai.Goal;
import com.destroystokyo.paper.entity.ai.GoalType;
import dev.magnetite.bridge.entity.MobControls;
import dev.magnetite.bridge.server.MagnetiteMobGoals.Usual;
import java.util.ArrayList;
import java.util.EnumSet;
import java.util.List;
import java.util.Set;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.ServerScoreboard;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.Difficulty;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.goal.FloatGoal;
import net.minecraft.world.entity.ai.goal.MeleeAttackGoal;
import net.minecraft.world.entity.ai.goal.PanicGoal;
import net.minecraft.world.entity.ai.goal.WrappedGoal;
import net.minecraft.world.entity.animal.rabbit.Rabbit;
import net.minecraft.world.entity.animal.sheep.Sheep;
import net.minecraft.world.entity.monster.skeleton.Skeleton;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.phys.Vec3;
import org.bukkit.Location;
import org.bukkit.entity.Mob;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Runs the goals and controls of a mob class of a plugin. */
@Tag("vanilla")
class OwnMobsVanillaTest {

    /** The mob in the world of the server. */
    private static final class Real implements OwnEntities.Body, OwnControls.Real, OwnGoals.Real {

        private final List<String> writes = new ArrayList<>();
        private final List<Goal<Mob>> added = new ArrayList<>();
        private List<Usual> usual = List.of();
        private int[] path;
        private LivingEntity target;
        private boolean shoots = true;

        @Override
        public boolean present() {
            return true;
        }

        @Override
        public boolean ticks() {
            return true;
        }

        @Override
        public Location place() {
            return new Location(null, 1, 64, 2);
        }

        @Override
        public Vector speed() {
            return new Vector();
        }

        @Override
        public double health() {
            return 8;
        }

        @Override
        public void move(Location to) {
            writes.add("move");
        }

        @Override
        public void push(Vector speed) {
            writes.add("push");
        }

        @Override
        public void heal(double health) {
            writes.add("heal");
        }

        @Override
        public void collide(boolean on) {
            writes.add("collide");
        }

        @Override
        public boolean grounded() {
            return false;
        }

        @Override
        public boolean wet() {
            return false;
        }

        @Override
        public void swing(boolean main) {
            writes.add("swing " + main);
        }

        @Override
        public void end(DamageSource source) {
            writes.add("end");
        }

        @Override
        public void forget() {
            writes.add("forget");
        }

        @Override
        public Boolean parent(int what, double amount, @Nullable DamageSource source) {
            return true;
        }

        @Override
        public List<Player> near() {
            return List.of();
        }

        @Override
        public LivingEntity target(@Nullable LivingEntity known) {
            return target;
        }

        @Override
        public void aim(@Nullable LivingEntity to) {
            writes.add("aim " + (to != null));
            target = to;
        }

        @Override
        public int[] path() {
            return path;
        }

        @Override
        public int[] plan(BlockPos to, int reach) {
            return new int[] {0, 1, to.getX(), to.getY(), to.getZ(), 1, 64, 2, 1, to.getX(), to.getY(), to.getZ(), 1};
        }

        @Override
        public void follow(int[] to, double speed) {
            writes.add("follow " + to[2] + " " + to[3] + " " + to[4] + " at " + speed);
            path = to;
        }

        @Override
        public void stop() {
            writes.add("stop");
            path = null;
        }

        @Override
        public void look(Vec3 at, float turn, float tilt) {
            writes.add("look " + at.x + " " + turn + " " + tilt);
        }

        @Override
        public void steer(Vec3 to, double speed) {
            writes.add("steer " + to.x + " at " + speed);
        }

        @Override
        public void strafe(float forward, float left) {
            writes.add("strafe " + forward + " " + left);
        }

        @Override
        public void jump() {
            writes.add("jump");
        }

        @Override
        public void aggressive(boolean on) {
            writes.add("aggressive " + on);
        }

        @Override
        public void use(boolean main) {
            writes.add("use " + main);
        }

        @Override
        public void release() {
            writes.add("release");
        }

        @Override
        public void strike(Entity to) {
            writes.add("strike");
        }

        @Override
        public boolean shoot(LivingEntity to, float power) {
            writes.add("shoot " + power);
            return shoots;
        }

        @Override
        public List<Usual> usual() {
            return usual;
        }

        @Override
        public void drop(List<Integer> uids) {
            writes.add("drop " + uids);
        }

        @Override
        public void restore(int uid, int priority) {
            writes.add("restore " + uid + " at " + priority);
        }

        @Override
        public void add(int priority, Goal<Mob> goal, boolean eachTick, boolean firm) {
            writes.add("add " + goal.getKey().getNamespacedKey().getKey() + " at " + priority + " " + eachTick + " "
                    + firm);
            added.add(goal);
        }

        @Override
        public void remove(Goal<Mob> goal) {
            writes.add("remove " + goal.getKey().getNamespacedKey().getKey());
            added.remove(goal);
        }

        @Override
        public MobControls.@Nullable Hit hurtBy() {
            return null;
        }

        private List<String> said() {
            List<String> out = List.copyOf(writes);
            writes.clear();
            return out;
        }
    }

    // Test classes may not name Minecraft types in their own methods.
    private static final class Made {

        /** A world without a server. */
        private static final class Nowhere extends ServerLevel {

            private Nowhere() {
                super(null, null, null, null, null, null, null, false);
            }

            @Override
            public int getNextEntityId() {
                return 9;
            }

            @Override
            public Difficulty getDifficulty() {
                return Difficulty.NORMAL;
            }

            @Override
            public BlockState getBlockState(BlockPos at) {
                return Blocks.AIR.defaultBlockState();
            }

            @Override
            public MinecraftServer getServer() {
                return Players.allocate(DedicatedServer.class);
            }

            @Override
            public FeatureFlagSet enabledFeatures() {
                return FeatureFlags.DEFAULT_FLAGS;
            }

            @Override
            public int getSeaLevel() {
                return 63;
            }

            @Override
            public long getGameTime() {
                return 0;
            }

            @Override
            public ServerScoreboard getScoreboard() {
                return new ServerScoreboard(null);
            }

            @Override
            public RegistryAccess registryAccess() {
                return VanillaRuntime.registries();
            }
        }

        /** A goal as a plugin writes it. */
        private static final class Patrol extends net.minecraft.world.entity.ai.goal.Goal {

            private final Animal mob;
            private final List<String> ran = new ArrayList<>();
            private boolean fails;

            Patrol(Animal mob) {
                this.mob = mob;
                setFlags(EnumSet.of(Flag.MOVE, Flag.LOOK));
            }

            @Override
            public boolean canUse() {
                if (fails) {
                    throw new IllegalStateException("a fault of a plugin");
                }
                return true;
            }

            @Override
            public boolean requiresUpdateEveryTick() {
                return true;
            }

            @Override
            public boolean isInterruptable() {
                return false;
            }

            @Override
            public void start() {
                ran.add("start");
                mob.getNavigation().moveTo(mob.getNavigation().createPath(Set.of(new BlockPos(5, 64, 5)), 1), 1.5);
            }

            @Override
            public void tick() {
                ran.add("tick at " + mob.getX());
                mob.getLookControl().setLookAt(7, 65, 7, 20, 30);
                mob.getJumpControl().jump();
            }

            @Override
            public void stop() {
                ran.add("stop");
                mob.getNavigation().stop();
            }
        }

        /** An animal as a plugin writes it. */
        private static class Animal extends Sheep {

            Animal() {
                super(EntityTypes.SHEEP, Players.allocate(Nowhere.class));
            }

            private List<WrappedGoal> goals() {
                return new ArrayList<>(goalSelector.getAvailableGoals());
            }

            private void give(int priority, net.minecraft.world.entity.ai.goal.Goal goal) {
                goalSelector.addGoal(priority, goal);
            }

            private void take(net.minecraft.world.entity.ai.goal.Goal goal) {
                goalSelector.removeGoal(goal);
            }
        }

        /** An animal that writes its own goals. */
        private static final class Guard extends Animal {

            @Override
            protected void registerGoals() {
                goalSelector.addGoal(0, new FloatGoal(this));
                goalSelector.addGoal(3, new PanicGoal(this, 9));
                goalSelector.addGoal(4, new Patrol(this));
            }
        }

        /** A rabbit as a plugin writes it. */
        private static final class Hopper extends Rabbit {

            Hopper() {
                super(EntityTypes.RABBIT, Players.allocate(Nowhere.class));
            }

            private int goals() {
                return goalSelector.getAvailableGoals().size() + targetSelector.getAvailableGoals().size();
            }

            private void bite() {
                goalSelector.addGoal(4, new MeleeAttackGoal(this, 1.4, true));
            }

            private void calm() {
                goalSelector.removeAllGoals(goal -> goal instanceof MeleeAttackGoal);
            }
        }

        /** A skeleton with a bow. */
        private static final class Archer extends Skeleton {

            private int volley;
            private boolean fails;

            Archer() {
                super(EntityTypes.SKELETON, Players.allocate(Nowhere.class));
            }

            @Override
            public void performRangedAttack(LivingEntity target, float power) {
                for (int i = 0; i < volley; i++) {
                    super.performRangedAttack(target, power / 2);
                }
                if (fails) {
                    throw new IllegalStateException("a fault of a plugin");
                }
            }

            private void arm(boolean bow) {
                setItemSlot(EquipmentSlot.MAINHAND, new ItemStack(bow ? Items.BOW : Items.STONE_SWORD));
                reassessWeaponGoal();
            }
        }

        private static byte[] data(int rabbit) {
            CompoundTag tag = new CompoundTag();
            tag.putInt("RabbitType", rabbit);
            tag.putInt("Age", -1);
            for (String flag : List.of("IsBaby", "CanBreakDoors", "SkeletonTrap", "Trusting", "Sitting")) {
                tag.putBoolean(flag, true);
            }
            return Tags.write(tag);
        }

        // What a mob of a type of the game with some data gives to Java.
        private static List<String> added(EntityType<?> type, byte[] data) {
            Real real = new Real();
            if (type.create(Players.allocate(Nowhere.class), EntitySpawnReason.LOAD)
                    instanceof net.minecraft.world.entity.Mob mob) {
                OwnEntities.Own own = own(mob, real);
                for (int i = 0; i < 3; i++) {
                    own.learn();
                    own.refresh(data);
                }
                own.learn();
            }
            return real.writes.stream().filter(write -> write.startsWith("add")).map(write -> type + " " + write)
                    .toList();
        }

        private static OwnEntities.Own own(net.minecraft.world.entity.Mob mob, Real real) {
            OwnEntities.Own own = new OwnEntities.Own(mob, real, OwnMethod.writtenBy(mob.getClass()), real);
            OwnEntities.follow(own);
            return own;
        }
    }

    private static List<Usual> sheep() {
        return List.of(new Usual(1, "float", 0, false), new Usual(2, "panic", 1, false),
                new Usual(3, "breed", 2, false), new Usual(4, "tempt", 3, false),
                new Usual(5, "follow_parent", 4, false), new Usual(6, "eat_block", 5, false),
                new Usual(7, "water_avoiding_random_stroll", 6, false), new Usual(8, "look_at_player", 7, false),
                new Usual(9, "random_look_around", 8, false), new Usual(10, "extra", 9, false));
    }

    @Test
    void aClassWithTheUsualGoalsCostsNothing() {
        Real real = new Real();
        OwnEntities.Own own = Made.own(new Made.Animal(), real);
        own.learn();
        own.tick();
        assertEquals(List.of(), real.said());
    }

    @Test
    void theGoalsOfAClassReplaceTheUsualOnes() {
        Real real = new Real();
        real.usual = sheep();
        Made.own(new Made.Guard(), real).learn();
        assertEquals(List.of("drop [2, 3, 4, 5, 6, 7, 8, 9]", "add panic at 3 false false",
                "add patrol at 4 true true"), real.said());
        assertEquals(EnumSet.of(GoalType.MOVE, GoalType.LOOK), real.added.get(1).getTypes());
    }

    @Test
    void laterChangesOfTheGoalsReachTheServer() {
        Real real = new Real();
        real.usual = sheep();
        Made.Animal animal = new Made.Animal();
        OwnEntities.Own own = Made.own(animal, real);
        own.learn();
        Made.Patrol patrol = new Made.Patrol(animal);
        animal.give(2, patrol);
        own.tick();
        assertEquals(List.of("add patrol at 2 true true"), real.said());
        animal.take(patrol);
        own.tick();
        assertEquals(List.of("remove patrol"), real.said());
        WrappedGoal swim = animal.goals().getFirst();
        animal.take(swim.getGoal());
        own.tick();
        assertEquals(List.of("drop [1]"), real.said());
        animal.give(6, swim.getGoal());
        own.tick();
        assertEquals(List.of("restore 1 at 6"), real.said());
        animal.goals().forEach(goal -> animal.take(goal.getGoal()));
        own.tick();
        assertEquals(List.of("drop [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]"), real.said());
    }

    @Test
    void aMobTradesItsWeaponGoalsItself() {
        Real real = new Real();
        Made.Archer archer = new Made.Archer();
        OwnEntities.Own own = Made.own(archer, real);
        own.learn();
        archer.arm(true);
        own.learn();
        archer.arm(false);
        own.learn();
        assertEquals(List.of(), real.said());
    }

    @Test
    void theGoalsOfTheDataRunOnce() {
        Real real = new Real();
        real.usual = List.of(new Usual(1, "float", 1, false), new Usual(2, "melee_attack", 4, false),
                new Usual(3, "hurt_by", 1, true), new Usual(4, "nearest_attackable", 2, true),
                new Usual(5, "nearest_attackable", 2, true));
        Made.Hopper hopper = new Made.Hopper();
        OwnEntities.Own own = Made.own(hopper, real);
        own.learn();
        own.push();
        real.said();
        int calm = hopper.goals();
        for (int i = 0; i < 3; i++) {
            own.refresh(Made.data(99));
            own.learn();
            assertEquals(calm + 4, hopper.goals(), "the same data brings nothing more");
        }
        assertEquals(List.of(), real.said());
        hopper.bite();
        own.learn();
        assertEquals(List.of("add melee_attack at 4 true false"), real.said(), "one more of the plugin runs in Java");
        hopper.calm();
        own.learn();
        assertEquals(List.of("remove melee_attack", "drop [2]"), real.said());
    }

    @Test
    void theDataOfNoTypeBringsAGoalToJava() {
        List<String> added = new ArrayList<>();
        int types = 0;
        for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
            // A villager has no goals and needs a whole world.
            if (type == EntityTypes.VILLAGER) {
                continue;
            }
            types++;
            added.addAll(Made.added(type, Made.data(0)));
            added.addAll(Made.added(type, Made.data(99)));
        }
        assertTrue(types > 100);
        assertEquals(List.of(), added);
    }

    @Test
    void aClassShootsItsOwnWay() {
        Real real = new Real();
        Made.Archer archer = new Made.Archer();
        OwnEntities.Own own = Made.own(archer, real);
        assertTrue(OwnMethod.writtenBy(Made.Archer.class).contains(OwnMethod.SHOOT));
        assertTrue(OwnCalls.shoot(own, archer, 1));
        assertEquals(List.of(), real.said(), "it may shoot nothing");
        archer.volley = 3;
        assertTrue(OwnCalls.shoot(own, archer, 1));
        assertEquals(List.of("shoot 0.5", "shoot 0.5", "shoot 0.5"), real.said());
        archer.fails = true;
        assertTrue(OwnCalls.shoot(own, archer, 1), "the parent method shot before the failure");
        real.said();
        archer.volley = 0;
        assertFalse(OwnCalls.shoot(own, archer, 1));
        assertFalse(OwnCalls.shoot(Made.own(new Made.Animal(), real), archer, 1), "a sheep cannot shoot");
    }

    @Test
    void aGoalShootsThroughTheServer() {
        Real real = new Real();
        Made.Archer archer = new Made.Archer();
        archer.volley = 1;
        Made.own(archer, real).learn();
        archer.performRangedAttack(archer, 1);
        assertEquals(List.of("shoot 0.5"), real.said());
    }

    @Test
    void whatAGoalAsksOfTheControlsReachesTheServer() {
        Real real = new Real();
        Made.Animal animal = new Made.Animal();
        Made.Patrol patrol = new Made.Patrol(animal);
        animal.give(2, patrol);
        Made.own(animal, real).learn();
        real.said();
        Goal<Mob> goal = real.added.getFirst();
        assertTrue(goal.shouldActivate());
        goal.start();
        assertEquals(List.of("follow 5 64 5 at 1.5"), real.said());
        goal.tick();
        assertEquals(List.of("start", "tick at 1.0"), patrol.ran);
        assertEquals(List.of("look 7.0 20.0 30.0", "jump"), real.said());
        real.path[0] = 1;
        goal.tick();
        assertEquals(1, animal.getNavigation().getPath().getNextNodeIndex());
        assertEquals(List.of("look 7.0 20.0 30.0", "jump"), real.said(), "the same path is not walked twice");
        goal.stop();
        assertEquals(List.of("stop"), real.said());
    }

    @Test
    void aFinishedPathIsDone() {
        Real real = new Real();
        Made.Animal animal = new Made.Animal();
        OwnEntities.Own own = Made.own(animal, real);
        own.learn();
        animal.getNavigation().moveTo(animal.getNavigation().createPath(Set.of(new BlockPos(5, 64, 5)), 1), 1);
        own.tick();
        assertFalse(animal.getNavigation().isDone());
        real.path = null;
        own.tick();
        assertTrue(animal.getNavigation().isDone());
        assertEquals(List.of("follow 5 64 5 at 1.0"), real.said());
    }

    @Test
    void aStepAsideReachesTheMobOnce() {
        Real real = new Real();
        Made.Animal animal = new Made.Animal();
        OwnEntities.Own own = Made.own(animal, real);
        own.learn();
        animal.getMoveControl().strafe(0.5F, -0.5F);
        own.tick();
        assertEquals(List.of("strafe 0.5 -0.5"), real.said());
        own.tick();
        assertEquals(List.of(), real.said());
    }

    @Test
    void whatAPluginAsksBetweenTicksIsKept() {
        Real real = new Real();
        Made.Animal animal = new Made.Animal();
        OwnEntities.Own own = Made.own(animal, real);
        own.learn();
        own.tick();
        Made.Animal prey = new Made.Animal();
        animal.setTarget(prey);
        animal.getMoveControl().setWantedPosition(3, 64, 3, 2);
        animal.setAggressive(true);
        own.tick();
        assertEquals(List.of("aim true", "aggressive true", "steer 3.0 at 2.0"), real.said());
        assertSame(prey, animal.getTargetUnchecked());
        real.target = null;
        own.tick();
        assertNull(animal.getTargetUnchecked());
        assertEquals(List.of(), real.said());
        animal.give(2, new Made.Patrol(animal));
        own.tick();
        real.said();
        animal.setTarget(prey);
        assertTrue(real.added.getFirst().shouldActivate());
        assertEquals(List.of("aim true"), real.said());
    }

    @Test
    void aGoalStrikesThroughTheServer() {
        Real real = new Real();
        Made.Animal animal = new Made.Animal();
        Made.own(animal, real).learn();
        assertTrue(animal.doHurtTarget(null, animal));
        assertEquals(List.of("strike"), real.said());
    }

    @Test
    void aFailedGoalDoesNotRun() {
        Real real = new Real();
        Made.Animal animal = new Made.Animal();
        Made.Patrol patrol = new Made.Patrol(animal);
        patrol.fails = true;
        animal.give(2, patrol);
        Made.own(animal, real).learn();
        assertFalse(real.added.getFirst().shouldActivate());
        patrol.fails = false;
        assertTrue(real.added.getFirst().shouldActivate());
    }
}
