package dev.magnetite.bridge.server;

import com.destroystokyo.paper.entity.ai.Goal;
import com.destroystokyo.paper.entity.ai.GoalKey;
import com.destroystokyo.paper.entity.ai.GoalType;
import com.destroystokyo.paper.entity.ai.MobGoals;
import com.destroystokyo.paper.entity.ai.VanillaGoal;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Collection;
import java.util.EnumSet;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.BooleanSupplier;
import java.util.function.Predicate;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.NamespacedKey;
import org.bukkit.entity.Mob;
import org.jspecify.annotations.Nullable;

/** The Paper mob goal API over the Rust goal selectors. */
public final class MagnetiteMobGoals implements MobGoals {

    /** The one instance the server hands out. */
    public static final MagnetiteMobGoals INSTANCE = new MagnetiteMobGoals();

    private static final int LIST = 0;
    private static final int REMOVE = 1;
    private static final int ADD = 2;
    private static final int DRAIN = 3;
    private static final int ANSWER = 4;
    private static final int RESTORE = 5;
    private static final int CALL = 6;

    private static final int CALL_USE = 0;
    private static final int CALL_STAY = 1;
    private static final int CALL_START = 2;
    private static final int CALL_STOP = 3;
    private static final int CALL_TICK = 4;

    private static final int F_MOVE = 1;
    private static final int F_LOOK = 2;
    private static final int F_JUMP = 4;
    private static final int F_TARGET = 8;
    private static final int F_UNKNOWN = 16;
    private static final int EACH_TICK = 32;
    private static final int FIRM = 64;

    private static final int START = 1;
    private static final int TICK = 2;
    private static final int STOP = 3;
    private static final int ASKED_USE = 1;
    private static final int ASKED_STAY = 2;
    private static final int HAS_USE = 1;
    private static final int HAS_STAY = 2;

    private static final Logger LOG = Logger.getLogger("Magnetite");
    private static volatile @Nullable Map<String, GoalKey<?>> vanillaKeys;

    /** A plugin goal on one mob. */
    private static final class Entry {
        final int mob;
        final Goal<?> goal;
        boolean running;

        Entry(int mob, Goal<?> goal) {
            this.mob = mob;
            this.goal = goal;
        }
    }

    /** A goal that Rust runs itself. */
    public record Usual(int uid, String key, int priority, boolean targets) {
    }

    /** One goal of a listing. */
    private record Info(int uid, String key, int priority, int flags, boolean running, int plugin) {
    }

    // Plugin goals by id. Only the Server thread touches them.
    private final Map<Integer, Entry> entries = new HashMap<>();
    private final Map<Integer, List<Integer>> byMob = new LinkedHashMap<>();
    private int nextId = 1;

    private MagnetiteMobGoals() {
    }

    /** Runs the plugin goals once per tick. Called on the Server thread in the main window. */
    public static void tickAll() {
        INSTANCE.tick();
    }

    // Keys of the generated VanillaGoal constants by name.
    static Map<String, GoalKey<?>> vanillaKeys() {
        Map<String, GoalKey<?>> known = vanillaKeys;
        if (known != null) {
            return known;
        }
        Map<String, GoalKey<?>> out = new HashMap<>();
        for (Field f : VanillaGoal.class.getFields()) {
            if (Modifier.isStatic(f.getModifiers()) && f.getType() == GoalKey.class) {
                try {
                    GoalKey<?> key = (GoalKey<?>) f.get(null);
                    out.put(key.getNamespacedKey().getKey(), key);
                } catch (IllegalAccessException e) {
                    // Constants are public.
                }
            }
        }
        vanillaKeys = out;
        return out;
    }

    static int flagsOf(Collection<GoalType> types) {
        int flags = 0;
        for (GoalType t : types) {
            flags |= switch (t) {
                case MOVE -> F_MOVE;
                case LOOK -> F_LOOK;
                case JUMP -> F_JUMP;
                case TARGET -> F_TARGET;
                case UNKNOWN_BEHAVIOR -> F_UNKNOWN;
            };
        }
        return flags;
    }

    static EnumSet<GoalType> typesOf(int flags) {
        EnumSet<GoalType> out = EnumSet.noneOf(GoalType.class);
        if ((flags & F_MOVE) != 0) {
            out.add(GoalType.MOVE);
        }
        if ((flags & F_LOOK) != 0) {
            out.add(GoalType.LOOK);
        }
        if ((flags & F_JUMP) != 0) {
            out.add(GoalType.JUMP);
        }
        if ((flags & F_TARGET) != 0) {
            out.add(GoalType.TARGET);
        }
        if ((flags & F_UNKNOWN) != 0) {
            out.add(GoalType.UNKNOWN_BEHAVIOR);
        }
        return out;
    }

    private static Wire.Reader call(Wire.Writer w) {
        HostCall.Result r = HostCall.call(HostCall.MOB_GOALS, 0, w.toBytes());
        if (r.code() == -2) {
            throw new IllegalStateException("Mob goals can only be used on the main thread");
        }
        if (!r.ok()) {
            throw new IllegalArgumentException("Not a mob with goals");
        }
        return r.reader();
    }

    private static List<Info> list(int mob) {
        Wire.Reader in = call(new Wire.Writer().i32(LIST).i32(mob));
        int n = in.i32();
        List<Info> out = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            out.add(new Info(in.i32(), in.text(), in.i32(), in.i32(), in.i32() != 0, in.i32()));
        }
        return out;
    }

    private static void remove(int mob, List<Integer> uids) {
        if (uids.isEmpty()) {
            return;
        }
        Wire.Writer w = new Wire.Writer().i32(REMOVE).i32(mob).i32(uids.size());
        for (int uid : uids) {
            w.i32(uid);
        }
        call(w);
    }

    /** Returns the goals of a mob that Rust runs itself. */
    public static List<Usual> usual(Mob mob) {
        List<Usual> out = new ArrayList<>();
        for (Info info : list(mob.getEntityId())) {
            if (info.plugin() < 0) {
                out.add(new Usual(info.uid(), info.key(), info.priority(), (info.flags() & F_TARGET) != 0));
            }
        }
        return out;
    }

    /** Takes goals that Rust runs itself away. */
    public static void drop(Mob mob, List<Integer> uids) {
        remove(mob.getEntityId(), uids);
    }

    /** Gives a goal that Rust runs itself back with a priority. */
    public static void restore(Mob mob, int uid, int priority) {
        call(new Wire.Writer().i32(RESTORE).i32(mob.getEntityId()).i32(uid).i32(priority));
    }

    // The API goal of a listed goal.
    @SuppressWarnings("unchecked")
    private <T extends Mob> @Nullable Goal<T> goalOf(T mob, Info info) {
        if (info.plugin() >= 0) {
            Entry e = entries.get(info.plugin());
            return e == null ? null : (Goal<T>) e.goal;
        }
        GoalKey<?> key = vanillaKeys().get(info.key());
        if (key == null) {
            key = GoalKey.of(Mob.class, NamespacedKey.minecraft(info.key()));
        }
        return new VanillaGoalView<>(mob.getEntityId(), info.uid(), (GoalKey<T>) key, typesOf(info.flags()));
    }

    // True when a listed goal has the key.
    private boolean matches(Mob mob, Info info, GoalKey<?> key) {
        if (info.plugin() >= 0) {
            Entry e = entries.get(info.plugin());
            return e != null && key.equals(e.goal.getKey());
        }
        return key.getNamespacedKey().equals(NamespacedKey.minecraft(info.key()))
                && key.getEntityClass().isInstance(mob);
    }

    private <T extends Mob> List<Goal<T>> collect(T mob, Predicate<Info> filter) {
        List<Goal<T>> out = new ArrayList<>();
        for (Info info : list(mob.getEntityId())) {
            if (filter.test(info)) {
                Goal<T> g = goalOf(mob, info);
                if (g != null) {
                    out.add(g);
                }
            }
        }
        return out;
    }

    // Removes listed goals.
    private void removeWhere(Mob mob, Predicate<Info> filter) {
        int id = mob.getEntityId();
        List<Integer> uids = new ArrayList<>();
        for (Info info : list(id)) {
            if (!filter.test(info)) {
                continue;
            }
            uids.add(info.uid());
            if (info.plugin() >= 0) {
                Entry e = forget(info.plugin());
                if (e != null && (e.running || info.running())) {
                    safely(e, () -> e.goal.stop());
                }
            }
        }
        remove(id, uids);
    }

    private @Nullable Entry forget(int pluginId) {
        Entry e = entries.remove(pluginId);
        if (e != null) {
            List<Integer> ids = byMob.get(e.mob);
            if (ids != null) {
                ids.remove(Integer.valueOf(pluginId));
                if (ids.isEmpty()) {
                    byMob.remove(e.mob);
                }
            }
        }
        return e;
    }

    @Override
    public <T extends Mob> void addGoal(T mob, int priority, Goal<T> goal) {
        Objects.requireNonNull(goal, "goal");
        int id = mob.getEntityId();
        if (goal instanceof VanillaGoalView<?> view) {
            // Adding a vanilla goal object back.
            if (view.mob == id) {
                restore(mob, view.uid, priority);
            }
            return;
        }
        add(id, priority, goal, 0);
    }

    /** Adds a goal that may tick in every tick and may keep others from stopping it. */
    public void addGoal(Mob mob, int priority, Goal<?> goal, boolean eachTick, boolean firm) {
        add(mob.getEntityId(), priority, goal, (eachTick ? EACH_TICK : 0) | (firm ? FIRM : 0));
    }

    private void add(int id, int priority, Goal<?> goal, int more) {
        int pluginId = nextId++;
        call(new Wire.Writer().i32(ADD).i32(id).i32(pluginId).i32(priority).i32(flagsOf(goal.getTypes()) | more));
        entries.put(pluginId, new Entry(id, goal));
        byMob.computeIfAbsent(id, k -> new ArrayList<>()).add(pluginId);
    }

    @Override
    public <T extends Mob> void removeGoal(T mob, Goal<T> goal) {
        if (goal instanceof VanillaGoalView<?> view) {
            if (view.mob == mob.getEntityId()) {
                removeWhere(mob, info -> info.uid() == view.uid && info.plugin() < 0);
            }
            return;
        }
        removeWhere(mob, info -> {
            Entry e = info.plugin() >= 0 ? entries.get(info.plugin()) : null;
            return e != null && e.goal == goal;
        });
    }

    @Override
    public <T extends Mob> void removeAllGoals(T mob) {
        removeWhere(mob, info -> true);
    }

    @Override
    public <T extends Mob> void removeAllGoals(T mob, GoalType type) {
        int flag = flagsOf(List.of(type));
        removeWhere(mob, info -> (info.flags() & flag) != 0);
    }

    @Override
    public <T extends Mob> void removeGoal(T mob, GoalKey<T> key) {
        removeWhere(mob, info -> matches(mob, info, key));
    }

    @Override
    public <T extends Mob> boolean hasGoal(T mob, GoalKey<T> key) {
        for (Info info : list(mob.getEntityId())) {
            if (matches(mob, info, key)) {
                return true;
            }
        }
        return false;
    }

    @Override
    public <T extends Mob> @Nullable Goal<T> getGoal(T mob, GoalKey<T> key) {
        for (Info info : list(mob.getEntityId())) {
            if (matches(mob, info, key)) {
                return goalOf(mob, info);
            }
        }
        return null;
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getGoals(T mob, GoalKey<T> key) {
        return collect(mob, info -> matches(mob, info, key));
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getAllGoals(T mob) {
        return collect(mob, info -> true);
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getAllGoals(T mob, GoalType type) {
        int flag = flagsOf(List.of(type));
        return collect(mob, info -> (info.flags() & flag) != 0);
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getAllGoalsWithout(T mob, GoalType type) {
        int flag = flagsOf(List.of(type));
        return collect(mob, info -> (info.flags() & flag) == 0);
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getRunningGoals(T mob) {
        return collect(mob, Info::running);
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getRunningGoals(T mob, GoalType type) {
        int flag = flagsOf(List.of(type));
        return collect(mob, info -> info.running() && (info.flags() & flag) != 0);
    }

    @Override
    public <T extends Mob> Collection<Goal<T>> getRunningGoalsWithout(T mob, GoalType type) {
        int flag = flagsOf(List.of(type));
        return collect(mob, info -> info.running() && (info.flags() & flag) == 0);
    }

    private static void safely(Entry e, Runnable r) {
        try {
            r.run();
        } catch (RuntimeException | LinkageError t) {
            LOG.log(Level.SEVERE, "Mob goal " + e.goal.getKey() + " threw", t);
        }
    }

    private static boolean ask(Entry e, BooleanSupplier q) {
        try {
            return q.getAsBoolean();
        } catch (RuntimeException | LinkageError t) {
            LOG.log(Level.SEVERE, "Mob goal " + e.goal.getKey() + " threw", t);
            return false;
        }
    }

    // Replays what the selectors did with plugin goals.
    private void tick() {
        if (byMob.isEmpty()) {
            return;
        }
        Wire.Writer w = new Wire.Writer().i32(DRAIN).i32(byMob.size());
        for (int mob : byMob.keySet()) {
            w.i32(mob);
        }
        HostCall.Result r = HostCall.call(HostCall.MOB_GOALS, 0, w.toBytes());
        if (!r.ok()) {
            return;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        List<int[]> answers = new ArrayList<>();
        for (int i = 0; i < n; i++) {
            int mob = in.i32();
            if (in.i32() == 0) {
                // The mob died or unloaded.
                List<Integer> ids = byMob.remove(mob);
                if (ids != null) {
                    ids.forEach(entries::remove);
                }
                continue;
            }
            int k = in.i32();
            for (int j = 0; j < k; j++) {
                int pluginId = in.i32();
                boolean running = in.i32() != 0;
                int asked = in.i32();
                byte[] events = in.bytes();
                Entry e = entries.get(pluginId);
                if (e == null) {
                    continue;
                }
                for (byte ev : events) {
                    switch (ev) {
                        case START -> {
                            e.running = true;
                            safely(e, () -> e.goal.start());
                        }
                        case TICK -> safely(e, () -> e.goal.tick());
                        case STOP -> {
                            e.running = false;
                            safely(e, () -> e.goal.stop());
                        }
                        default -> {
                            // Unknown events are skipped.
                        }
                    }
                }
                e.running = running;
                if ((asked & ASKED_USE) != 0 && !running) {
                    answers.add(new int[] {mob, pluginId, HAS_USE, ask(e, e.goal::shouldActivate) ? 1 : 0});
                }
                if ((asked & ASKED_STAY) != 0 && running) {
                    answers.add(new int[] {mob, pluginId, HAS_STAY, ask(e, e.goal::shouldStayActive) ? 1 : 0});
                }
            }
        }
        if (!answers.isEmpty()) {
            Wire.Writer a = new Wire.Writer().i32(ANSWER).i32(answers.size());
            for (int[] x : answers) {
                a.i32(x[0]).i32(x[1]).i32(x[2]).i32(x[3]);
            }
            HostCall.call(HostCall.MOB_GOALS, 0, a.toBytes());
        }
    }

    /** A vanilla goal as plugins see it. */
    static final class VanillaGoalView<T extends Mob> implements VanillaGoal<T> {
        final int mob;
        final int uid;
        private final GoalKey<T> key;
        private final EnumSet<GoalType> types;

        VanillaGoalView(int mob, int uid, GoalKey<T> key, EnumSet<GoalType> types) {
            this.mob = mob;
            this.uid = uid;
            this.key = key;
            this.types = types;
        }

        // Runs one goal method in Rust.
        private boolean run(int call) {
            HostCall.Result r = HostCall.call(HostCall.MOB_GOALS, 0,
                    new Wire.Writer().i32(CALL).i32(mob).i32(uid).i32(call).toBytes());
            if (r.code() == -2) {
                throw new IllegalStateException("Mob goals can only be used on the main thread");
            }
            return r.ok() && r.reader().i32() != 0;
        }

        @Override
        public boolean shouldActivate() {
            return run(CALL_USE);
        }

        @Override
        public boolean shouldStayActive() {
            return run(CALL_STAY);
        }

        @Override
        public void start() {
            run(CALL_START);
        }

        @Override
        public void stop() {
            run(CALL_STOP);
        }

        @Override
        public void tick() {
            run(CALL_TICK);
        }

        @Override
        public GoalKey<T> getKey() {
            return key;
        }

        @Override
        public EnumSet<GoalType> getTypes() {
            return types.clone();
        }

        @Override
        public boolean equals(@Nullable Object o) {
            return o instanceof VanillaGoalView<?> v && v.mob == mob && v.uid == uid;
        }

        @Override
        public int hashCode() {
            return 31 * mob + uid;
        }

        @Override
        public String toString() {
            return "VanillaGoal{" + key.getNamespacedKey() + "}";
        }
    }
}
