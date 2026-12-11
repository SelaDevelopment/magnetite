package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.entity.Pathfinder;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Mob;
import org.jspecify.annotations.Nullable;

/** The Paper pathfinder of a mob over Rust path navigation, planned in the main window. */
final class MobPathfinder implements Pathfinder {

    // Door and float rules per entity id, open doors, pass doors and float.
    private static final Map<Integer, boolean[]> RULES = new ConcurrentHashMap<>();

    private final Mob mob;
    private final int id;

    MobPathfinder(Mob mob, int id) {
        this.mob = mob;
        this.id = id;
    }

    /** A planned path, its nodes as block corners. */
    private record Result(World world, List<int[]> nodes, int next, @Nullable Location target)
            implements PathResult {

        private Location at(int[] n) {
            return new Location(world, n[0], n[1], n[2]);
        }

        @Override
        public List<Location> getPoints() {
            List<Location> out = new ArrayList<>(nodes.size());
            for (int[] n : nodes) {
                out.add(at(n));
            }
            return out;
        }

        @Override
        public int getNextPointIndex() {
            return next;
        }

        @Override
        public @Nullable Location getNextPoint() {
            return next < nodes.size() ? at(nodes.get(next)) : null;
        }

        @Override
        public @Nullable Location getFinalPoint() {
            return nodes.isEmpty() ? null : at(nodes.get(nodes.size() - 1));
        }

        @Override
        public boolean canReachFinalPoint() {
            // Like Path canReach, the last node is the block of the target.
            if (nodes.isEmpty()) {
                return false;
            }
            if (target == null) {
                return true;
            }
            int[] last = nodes.get(nodes.size() - 1);
            return last[0] == target.getBlockX() && last[1] == target.getBlockY() && last[2] == target.getBlockZ();
        }
    }

    private @Nullable Result read(HostCall.Result r, @Nullable Location target) {
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        int n = in.i32();
        int next = in.i32();
        List<int[]> nodes = new ArrayList<>(n);
        for (int i = 0; i < n; i++) {
            nodes.add(new int[] {in.i32(), in.i32(), in.i32()});
        }
        return nodes.isEmpty() ? null : new Result(mob.getWorld(), nodes, next, target);
    }

    private boolean[] rules() {
        return RULES.computeIfAbsent(id, k -> new boolean[] {false, true, true});
    }

    @Override
    public Mob getEntity() {
        return mob;
    }

    @Override
    public void stopPathfinding() {
        EntityHost.action(id, EntityHost.PATH_STOP, new byte[0]);
    }

    @Override
    public boolean hasPath() {
        return getCurrentPath() != null;
    }

    @Override
    public @Nullable PathResult getCurrentPath() {
        return read(EntityHost.ask(EntityHost.query(id, EntityHost.Q_PATH)), null);
    }

    @Override
    public @Nullable PathResult findPath(Location loc, int reachRange) {
        if (loc.getWorld() != null && loc.getWorld() != mob.getWorld()) {
            return null;
        }
        Wire.Writer w = EntityHost.query(id, EntityHost.Q_FIND_PATH).i64(EntityHost.bits(loc.getX()))
                .i64(EntityHost.bits(loc.getY())).i64(EntityHost.bits(loc.getZ()));
        return read(EntityHost.ask(w), loc);
    }

    @Override
    public @Nullable PathResult findPath(Entity target, int reachRange) {
        return findPath(target.getLocation(), reachRange);
    }

    @Override
    public boolean moveTo(PathResult path, double speed) {
        List<Location> points = path.getPoints();
        if (points.isEmpty()) {
            return false;
        }
        long[] args = new long[1 + points.size() * 3];
        args[0] = EntityHost.bits(speed);
        int i = 1;
        for (Location p : points) {
            args[i++] = p.getBlockX();
            args[i++] = p.getBlockY();
            args[i++] = p.getBlockZ();
        }
        EntityHost.action(id, EntityHost.PATH_FOLLOW, new byte[0], args);
        return true;
    }

    @Override
    public boolean canOpenDoors() {
        return rules()[0];
    }

    @Override
    public void setCanOpenDoors(boolean canOpenDoors) {
        rules()[0] = canOpenDoors;
    }

    @Override
    public boolean canPassDoors() {
        return rules()[1];
    }

    @Override
    public void setCanPassDoors(boolean canPassDoors) {
        rules()[1] = canPassDoors;
    }

    @Override
    public boolean canFloat() {
        return rules()[2];
    }

    @Override
    public void setCanFloat(boolean canFloat) {
        rules()[2] = canFloat;
    }
}
