package dev.magnetite.bridge.vanilla;

import com.destroystokyo.paper.entity.ai.Goal;
import com.destroystokyo.paper.entity.ai.GoalKey;
import com.destroystokyo.paper.entity.ai.GoalType;
import dev.magnetite.bridge.entity.MobControls;
import dev.magnetite.bridge.server.MagnetiteMobGoals.Usual;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.EnumSet;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.BooleanSupplier;
import java.util.function.Consumer;
import java.util.function.Predicate;
import net.minecraft.core.Holder;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.resources.ResourceKey;
import net.minecraft.tags.TagKey;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.ai.goal.GoalSelector;
import net.minecraft.world.entity.ai.goal.WrappedGoal;
import net.minecraft.world.entity.ai.targeting.TargetingConditions;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.Block;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** Gives the goals of a plugin class to Rust and runs those that Rust does not have. */
final class OwnGoals {

    // Ticks a mob remembers who hurt it.
    private static final int GRUDGE = 100;
    // A part of a goal that differs between mobs of a type.
    private static final Object ANY = new Object();
    // Mobs of a type that are compared to find what chance decides.
    private static final int TWINS = 8;

    private static final Map<EntityType<?>, List<Shape>> USUAL = new ConcurrentHashMap<>();
    private static final ClassValue<Field[]> FIELDS = new ClassValue<>() {
        @Override
        protected Field[] computeValue(Class<?> type) {
            List<Field> out = new ArrayList<>();
            for (Class<?> at = type; at != null && at != Object.class; at = at.getSuperclass()) {
                for (Field field : at.getDeclaredFields()) {
                    if (!Modifier.isStatic(field.getModifiers()) && field.trySetAccessible()) {
                        out.add(field);
                    }
                }
            }
            return out.toArray(new Field[0]);
        }
    };
    // The fields of the Minecraft parents of a mob that hold goals.
    private static final ClassValue<Field[]> TRADED = new ClassValue<>() {
        @Override
        protected Field[] computeValue(Class<?> type) {
            return Arrays.stream(FIELDS.get(type)).filter(field -> OwnMethod.ofGame(field.getDeclaringClass())
                    && net.minecraft.world.entity.ai.goal.Goal.class.isAssignableFrom(field.getType()))
                    .toArray(Field[]::new);
        }
    };
    // The fields of a goal that hold entities.
    private static final ClassValue<Field[]> ENTITIES = new ClassValue<>() {
        @Override
        protected Field[] computeValue(Class<?> type) {
            return Arrays.stream(FIELDS.get(type)).filter(field -> Entity.class.isAssignableFrom(field.getType()))
                    .toArray(Field[]::new);
        }
    };

    /** The goals of the mob in Rust. */
    interface Real {

        /** Returns the goals that Rust runs itself. */
        List<Usual> usual();

        /** Takes goals away. */
        void drop(List<Integer> uids);

        /** Gives a goal back with a priority. */
        void restore(int uid, int priority);

        /** Lets the selector of Rust run a goal. */
        void add(int priority, Goal<org.bukkit.entity.Mob> goal, boolean eachTick, boolean firm);

        /** Takes a goal away again. */
        void remove(Goal<org.bukkit.entity.Mob> goal);

        /** Returns who hurt the mob last. */
        MobControls.@Nullable Hit hurtBy();
    }

    /** What tells two goals of a mob apart. A mob of the game trades those in its fields itself. */
    private record Shape(Class<?> type, int priority, boolean targets, boolean traded, List<Object> parts) {

        private boolean like(Shape other) {
            if (traded || other.traded) {
                return traded == other.traded && targets == other.targets && priority == other.priority;
            }
            if (type != other.type || targets != other.targets) {
                return false;
            }
            for (int i = 0; i < parts.size(); i++) {
                if (parts.get(i) != ANY && !parts.get(i).equals(other.parts.get(i))) {
                    return false;
                }
            }
            return true;
        }

        // Leaves out what chance decides.
        private Shape without(Shape twin) {
            List<Object> out = new ArrayList<>(parts);
            for (int i = 0; i < out.size(); i++) {
                if (!out.get(i).equals(twin.parts.get(i))) {
                    out.set(i, ANY);
                }
            }
            return new Shape(type, priority, targets, traded, out);
        }
    }

    /** One goal of the mob. */
    private static final class Slot {

        private final Shape shape;
        // The goal of Rust or minus one.
        private int uid = -1;
        private int priority;
        private boolean on = true;
        private @Nullable WrappedGoal held;
        private @Nullable Run run;

        private Slot(Shape shape) {
            this.shape = shape;
            this.priority = shape.priority();
        }
    }

    private final OwnEntities.Own own;
    private final Mob mob;
    private final Real real;
    private final List<Slot> slots = new ArrayList<>();
    // Goals of Rust that no goal of the type stands for.
    private final List<Usual> others = new ArrayList<>();
    // The numbers of the goals that Rust listed.
    private final Set<Integer> listed = new HashSet<>();
    private WrappedGoal[] seen = new WrappedGoal[0];
    private boolean numbered;
    private int runs;
    private int sensed = -1;
    private long hurtAt = -1;
    private boolean wet;

    OwnGoals(OwnEntities.Own own, Mob mob, Real real) {
        this.own = own;
        this.mob = mob;
        this.real = real;
        usual(mob).forEach(shape -> slots.add(new Slot(shape)));
    }

    /** Tells whether goals of the plugin class run in Java. */
    boolean any() {
        return runs > 0;
    }

    private static Collection<WrappedGoal> goals(GoalSelector selector) {
        return selector.getAvailableGoals();
    }

    // The goals a mob of the type has without a plugin.
    private static List<Shape> usual(Mob mob) {
        List<Shape> known = USUAL.get(mob.getType());
        if (known == null) {
            List<Shape> out = shapes(mob, plain -> { });
            for (int i = 0; i < TWINS; i++) {
                List<Shape> twin = shapes(mob, plain -> { });
                for (int at = 0; at < Math.min(out.size(), twin.size()); at++) {
                    if (twin.get(at).type() == out.get(at).type()) {
                        out.set(at, out.get(at).without(twin.get(at)));
                    }
                }
            }
            known = List.copyOf(out);
            USUAL.put(mob.getType(), known);
        }
        return known;
    }

    // The goals of a new mob of the type after it was changed.
    private static List<Shape> shapes(Mob mob, Consumer<Mob> change) {
        List<Shape> out = new ArrayList<>();
        if (mob.getType().create(mob.level(), EntitySpawnReason.LOAD) instanceof Mob plain) {
            change.accept(plain);
            Selectors all = Selectors.of(plain);
            goals(all.goals()).forEach(goal -> out.add(shape(plain, goal, false)));
            goals(all.targets()).forEach(goal -> out.add(shape(plain, goal, true)));
        }
        return out;
    }

    /** The selectors of a mob. */
    private record Selectors(GoalSelector goals, GoalSelector targets) {

        private static final Field GOALS = field("goalSelector");
        private static final Field TARGETS = field("targetSelector");

        private static Field field(String name) {
            try {
                Field field = Mob.class.getDeclaredField(name);
                field.setAccessible(true);
                return field;
            } catch (ReflectiveOperationException e) {
                throw new ExceptionInInitializerError(e);
            }
        }

        static Selectors of(Mob mob) {
            return new Selectors((GoalSelector) value(GOALS, mob), (GoalSelector) value(TARGETS, mob));
        }
    }

    private static @Nullable Object value(Field field, Object of) {
        try {
            return field.get(of);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    private static Shape shape(Mob mob, WrappedGoal goal, boolean targets) {
        boolean traded = Arrays.stream(TRADED.get(mob.getClass()))
                .anyMatch(field -> value(field, mob) == goal.getGoal());
        return new Shape(goal.getGoal().getClass(), goal.getPriority(), targets, traded, parts(mob, goal.getGoal()));
    }

    private static List<Object> parts(Mob mob, Object of) {
        List<Object> out = new ArrayList<>();
        for (Field field : FIELDS.get(of.getClass())) {
            out.add(part(mob, value(field, of)));
        }
        return out;
    }

    private static Object part(Mob mob, @Nullable Object value) {
        return switch (value) {
            case null -> "";
            case Mob self when self == mob -> Mob.class;
            case Number number -> number;
            case Boolean flag -> flag;
            case String text -> text;
            case Enum<?> constant -> constant;
            case EnumSet<?> flags -> flags.clone();
            case Class<?> type -> type == mob.getClass() ? Mob.class : type;
            case EntityType<?> type -> type;
            case Item item -> item;
            case Block block -> block;
            case TagKey<?> tag -> tag;
            case ResourceKey<?> key -> key;
            case Holder<?> holder -> holder;
            case Object[] many -> Arrays.stream(many).map(one -> part(mob, one)).toList();
            case TargetingConditions conditions -> parts(mob, conditions);
            default -> value.getClass();
        };
    }

    // The goals a mob of the type has with the data of this one.
    private List<Shape> bred() {
        List<Shape> out = OwnCalls.attempt(mob.getClass(), "addAdditionalSaveData", () -> {
            CompoundTag data = LiveEntity.saved(mob);
            return shapes(mob, plain -> LiveEntity.fill(plain, data));
        });
        return out == null ? List.of() : out;
    }

    // Tells whether Rust has one more goal like this than the known ones.
    private boolean more(List<Shape> bred, Shape shape) {
        return bred.stream().filter(other -> other.like(shape)).count()
                > slots.stream().filter(slot -> slot.run == null && slot.shape.like(shape)).count();
    }

    /** Loads data that brings goals the mob may have already. */
    void keep(Runnable load) {
        Selectors all = Selectors.of(mob);
        List<WrappedGoal> goals = List.copyOf(goals(all.goals()));
        List<WrappedGoal> targets = List.copyOf(goals(all.targets()));
        load.run();
        trim(all.goals(), goals);
        trim(all.targets(), targets);
    }

    // Takes new goals away that the mob had before.
    private static void trim(GoalSelector selector, List<WrappedGoal> before) {
        List<WrappedGoal> now = List.copyOf(goals(selector));
        for (WrappedGoal goal : now) {
            if (!holds(before, goal) && before.stream().anyMatch(old -> holds(now, old)
                    && old.getPriority() == goal.getPriority()
                    && old.getGoal().getClass() == goal.getGoal().getClass())) {
                selector.removeGoal(goal.getGoal());
            }
        }
    }

    /** Tells Rust about goals that came or went. */
    void sync() {
        Selectors all = Selectors.of(mob);
        if (same(all)) {
            return;
        }
        List<WrappedGoal> now = new ArrayList<>(goals(all.goals()));
        int split = now.size();
        now.addAll(goals(all.targets()));
        seen = now.toArray(new WrappedGoal[0]);
        slots.removeIf(slot -> slot.held != null && !holds(now, slot.held) && leaves(slot));
        List<Slot> made = new ArrayList<>();
        List<Shape> bred = null;
        for (int i = 0; i < now.size(); i++) {
            WrappedGoal goal = now.get(i);
            if (slots.stream().noneMatch(slot -> slot.held == goal)) {
                Shape shape = shape(mob, goal, i >= split);
                Slot slot = free(shape);
                if (slot == null && shape.traded()) {
                    continue;
                }
                if (slot == null && OwnMethod.ofGame(shape.type())) {
                    bred = bred == null ? bred() : bred;
                    if (more(bred, shape)) {
                        slot = new Slot(shape);
                        slots.add(slot);
                        numbered = false;
                    }
                }
                if (slot == null) {
                    slot = new Slot(shape);
                    slot.run = new Run(goal);
                    made.add(slot);
                }
                slot.held = goal;
            }
        }
        settle();
        for (Slot slot : made) {
            WrappedGoal goal = slot.held;
            real.add(goal.getPriority(), slot.run, goal.requiresUpdateEveryTick(), !goal.isInterruptable());
            runs++;
        }
        slots.addAll(made);
    }

    private static boolean holds(List<WrappedGoal> goals, WrappedGoal goal) {
        return goals.stream().anyMatch(known -> known == goal);
    }

    private boolean same(Selectors all) {
        int i = 0;
        for (WrappedGoal goal : goals(all.goals())) {
            if (i >= seen.length || seen[i++] != goal) {
                return false;
            }
        }
        for (WrappedGoal goal : goals(all.targets())) {
            if (i >= seen.length || seen[i++] != goal) {
                return false;
            }
        }
        return i == seen.length;
    }

    // Lets go of a goal the class took away. True when its place goes too.
    private boolean leaves(Slot slot) {
        slot.held = null;
        if (slot.run == null) {
            return false;
        }
        real.remove(slot.run);
        runs--;
        return true;
    }

    // A goal of the type that the class has too.
    private @Nullable Slot free(Shape shape) {
        Slot found = null;
        for (Slot slot : slots) {
            if (slot.held == null && slot.run == null && slot.shape.like(shape)
                    && (found == null || slot.priority == shape.priority())) {
                found = slot;
            }
        }
        return found;
    }

    // Lets Rust run the goals of the type that the class still has.
    private void settle() {
        List<Integer> drops = new ArrayList<>();
        List<Slot> moves = new ArrayList<>();
        for (Slot slot : slots) {
            if (slot.run != null) {
                continue;
            }
            int priority = slot.held == null ? slot.priority : slot.held.getPriority();
            boolean moved = slot.on && slot.held != null && priority != slot.priority;
            if (slot.on && slot.held == null || moved) {
                number();
                if (slot.uid >= 0) {
                    drops.add(slot.uid);
                }
                slot.on = false;
            }
            if (!slot.on && slot.held != null) {
                slot.priority = priority;
                slot.on = true;
                moves.add(slot);
            }
        }
        for (boolean targets : new boolean[] {false, true}) {
            Predicate<Slot> there = slot -> slot.run == null && slot.shape.targets() == targets;
            if (slots.stream().anyMatch(there) && slots.stream().filter(there).noneMatch(slot -> slot.on)) {
                others.stream().filter(goal -> goal.targets() == targets).forEach(goal -> drops.add(goal.uid()));
                others.removeIf(goal -> goal.targets() == targets);
            }
        }
        if (!drops.isEmpty()) {
            real.drop(drops);
        }
        for (Slot slot : moves) {
            if (slot.uid >= 0) {
                real.restore(slot.uid, slot.priority);
            }
        }
    }

    // Finds the goals of Rust that stand for those of the type.
    private void number() {
        if (numbered) {
            return;
        }
        numbered = true;
        real.usual().stream().filter(goal -> listed.add(goal.uid())).forEach(others::add);
        pair((slot, goal) -> goal.priority() == slot.shape.priority() && goal.key().equals(key(slot.shape.type())));
        pair((slot, goal) -> goal.key().equals(key(slot.shape.type())));
        pair((slot, goal) -> goal.priority() == slot.shape.priority());
    }

    /** Tells whether a goal of Rust stands for one of the type. */
    private interface Match {
        boolean test(Slot slot, Usual goal);
    }

    private void pair(Match match) {
        for (Slot slot : slots) {
            if (slot.run != null || slot.uid >= 0) {
                continue;
            }
            others.stream().filter(goal -> goal.targets() == slot.shape.targets() && match.test(slot, goal)).findFirst()
                    .ifPresent(goal -> {
                        slot.uid = goal.uid();
                        others.remove(goal);
                    });
        }
    }

    /** Returns the key that Paper gives a goal class. */
    static String key(Class<?> type) {
        String name = type.getName();
        name = name.substring(Math.max(name.lastIndexOf('.'), name.lastIndexOf('$')) + 1);
        String key = name.replace("TargetGoal", "").replace("Goal", "")
                .replaceAll("(?<=[a-z0-9])(?=[A-Z])", "_").toLowerCase(Locale.ROOT);
        return key.isEmpty() ? "goal" : key;
    }

    // Brings the mob up to date before a goal runs.
    private void refresh(WrappedGoal goal) {
        if (sensed != mob.tickCount) {
            sensed = mob.tickCount;
            mob.getSensing().tick();
            own.see();
            boolean swims = own.wet();
            if (swims || wet) {
                wet = swims;
                OwnControls.soak(mob);
            }
            MobControls.Hit hit = real.hurtBy();
            if (hit != null && hit.tick() != hurtAt) {
                hurtAt = hit.tick();
                mob.setLastHurtByMob(mob.level().getEntity(hit.by()) instanceof LivingEntity by ? by : null);
            }
            if (mob.getLastHurtByMob() != null && mob.tickCount - mob.getLastHurtByMobTimestamp() > GRUDGE) {
                mob.setLastHurtByMob(null);
            }
        }
        for (Field field : ENTITIES.get(goal.getGoal().getClass())) {
            if (value(field, goal.getGoal()) instanceof Entity other && other != mob) {
                LiveEntity.refresh(other);
            }
        }
    }

    /** A goal that Java runs for the selector of Rust. */
    private final class Run implements Goal<org.bukkit.entity.Mob> {

        private final WrappedGoal goal;

        private Run(WrappedGoal goal) {
            this.goal = goal;
        }

        private boolean run(String method, BooleanSupplier body) {
            if (mob.isRemoved()) {
                return false;
            }
            own.push();
            own.pull();
            refresh(goal);
            boolean done = Boolean.TRUE.equals(OwnCalls.attempt(goal.getGoal().getClass(), method, body::getAsBoolean));
            own.push();
            return done;
        }

        private void run(String method, Runnable body) {
            run(method, () -> {
                body.run();
                return true;
            });
        }

        @Override
        public boolean shouldActivate() {
            return run("canUse", goal::canUse);
        }

        @Override
        public boolean shouldStayActive() {
            return run("canContinueToUse", goal::canContinueToUse);
        }

        @Override
        public void start() {
            run("start", goal::start);
        }

        @Override
        public void stop() {
            run("stop", goal::stop);
        }

        @Override
        public void tick() {
            run("tick", goal::tick);
        }

        @Override
        public GoalKey<org.bukkit.entity.Mob> getKey() {
            return GoalKey.of(org.bukkit.entity.Mob.class, NamespacedKey.minecraft(key(goal.getGoal().getClass())));
        }

        @Override
        public EnumSet<GoalType> getTypes() {
            EnumSet<GoalType> out = EnumSet.noneOf(GoalType.class);
            goal.getFlags().forEach(flag -> out.add(GoalType.valueOf(flag.name())));
            return out;
        }
    }
}
