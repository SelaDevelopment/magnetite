package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.entity.Pathfinder;
import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Mob;
import org.jspecify.annotations.Nullable;

/** The Paper pathfinder of a mob over Rust path navigation. */
final class MobPathfinder implements Pathfinder {

    // Places in the numbers of a path.
    private static final int REACHED = 1;
    private static final int NODES = 5;
    private static final int NODE = 4;
    // Numbers of the path rules.
    private static final int OPENS_DOORS = 0;
    private static final int PASSES_DOORS = 1;
    private static final int FLOATS = 2;

    private final Mob mob;
    private final int id;
    private final MobControls controls;

    MobPathfinder(Mob mob, int id) {
        this.mob = mob;
        this.id = id;
        this.controls = new MobControls(id);
    }

    /** A planned path as the numbers that Rust gave for it. */
    private record Result(World world, int[] raw) implements PathResult {

        private Location at(int node) {
            int i = NODES + node * NODE;
            return new Location(world, raw[i], raw[i + 1], raw[i + 2]);
        }

        private int size() {
            return (raw.length - NODES) / NODE;
        }

        @Override
        public List<Location> getPoints() {
            List<Location> out = new ArrayList<>(size());
            for (int i = 0; i < size(); i++) {
                out.add(at(i));
            }
            return out;
        }

        @Override
        public int getNextPointIndex() {
            return raw[0];
        }

        @Override
        public @Nullable Location getNextPoint() {
            return raw[0] < size() ? at(raw[0]) : null;
        }

        @Override
        public @Nullable Location getFinalPoint() {
            return size() == 0 ? null : at(size() - 1);
        }

        @Override
        public boolean canReachFinalPoint() {
            return raw[REACHED] != 0;
        }
    }

    private @Nullable Result read(int @Nullable [] raw) {
        return raw == null ? null : new Result(mob.getWorld(), raw);
    }

    private boolean rule(int rule) {
        HostCall.Result r = EntityHost.ask(EntityHost.query(id, EntityHost.Q_PATH_RULES));
        if (!r.ok()) {
            return false;
        }
        Wire.Reader in = r.reader();
        for (int i = 0; i < rule; i++) {
            in.i32();
        }
        return in.i32() != 0;
    }

    private void rule(int rule, boolean on) {
        EntityHost.action(id, EntityHost.PATH_RULE, new byte[0], rule, on ? 1 : 0);
    }

    @Override
    public Mob getEntity() {
        return mob;
    }

    @Override
    public void stopPathfinding() {
        controls.stop();
    }

    @Override
    public boolean hasPath() {
        return getCurrentPath() != null;
    }

    @Override
    public @Nullable PathResult getCurrentPath() {
        return read(controls.path());
    }

    @Override
    public @Nullable PathResult findPath(Location loc, int reachRange) {
        Preconditions.checkArgument(loc != null, "Location can not be null");
        return find(loc, -1, reachRange);
    }

    @Override
    public @Nullable PathResult findPath(Entity target, int reachRange) {
        Preconditions.checkArgument(target != null, "Target can not be null");
        return find(target.getLocation(), target.getEntityId(), reachRange);
    }

    private @Nullable PathResult find(Location at, int target, int reach) {
        Preconditions.checkArgument(reach >= 0, "Reach range can not be negative");
        return read(controls.plan(at.getBlockX(), at.getBlockY(), at.getBlockZ(), reach, target));
    }

    @Override
    public boolean moveTo(PathResult path, double speed) {
        Preconditions.checkArgument(path != null, "PathResult can not be null");
        int[] raw = ((Result) path).raw();
        if (path.getNextPoint() == null) {
            return false;
        }
        controls.follow(raw, speed);
        return true;
    }

    @Override
    public boolean canOpenDoors() {
        return rule(OPENS_DOORS);
    }

    @Override
    public void setCanOpenDoors(boolean canOpenDoors) {
        rule(OPENS_DOORS, canOpenDoors);
    }

    @Override
    public boolean canPassDoors() {
        return rule(PASSES_DOORS);
    }

    @Override
    public void setCanPassDoors(boolean canPassDoors) {
        rule(PASSES_DOORS, canPassDoors);
    }

    @Override
    public boolean canFloat() {
        return rule(FLOATS);
    }

    @Override
    public void setCanFloat(boolean canFloat) {
        rule(FLOATS, canFloat);
    }
}
