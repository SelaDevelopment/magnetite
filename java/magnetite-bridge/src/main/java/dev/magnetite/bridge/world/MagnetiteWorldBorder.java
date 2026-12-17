package dev.magnetite.bridge.world;

import com.google.common.base.Preconditions;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractWorldBorder;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import org.bukkit.Location;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** World border. */
public final class MagnetiteWorldBorder extends AbstractWorldBorder {

    /** The size part of a border. */
    public static final int SIZE = 0;
    /** The part with the size a border moves to. */
    public static final int LERP = 1;
    /** The center part of a border. */
    public static final int CENTER = 2;
    /** The warning time part of a border. */
    public static final int WARNING_TIME = 3;
    /** The warning distance part of a border. */
    public static final int WARNING_DISTANCE = 4;

    /** Somebody who sees a border of their own. */
    @FunctionalInterface
    public interface Viewer {
        /** Shows one part of the border. */
        void show(MagnetiteWorldBorder border, int part);
    }

    private static final double MAX_SIZE = 59_999_968;
    private static final double MAX_CENTER = 29_999_984;

    private final @Nullable World world;
    private double centerX;
    private double centerZ;
    private double size = MAX_SIZE;
    private double target = MAX_SIZE;
    private long lerpTicks;
    private double damageBuffer = 5;
    private double damageAmount = 0.2;
    private int warningTicks = 300;
    private int warningDistance = 5;
    private final boolean remote;
    private final List<Viewer> viewers = new CopyOnWriteArrayList<>();

    /** Creates a border. */
    public MagnetiteWorldBorder(@Nullable World world) {
        this.world = world;
        this.remote = world != null && HostCall.available();
    }

    // The Rust world id.
    private int rustWorld() {
        return world instanceof MagnetiteWorld w ? w.rustId() : 0;
    }

    // Loads the Rust record into the fields.
    private synchronized void pull() {
        if (!remote) {
            return;
        }
        HostCall.Result r = HostCall.call(HostCall.BORDER_GET, rustWorld(), new byte[0]);
        if (!r.ok()) {
            return;
        }
        Wire.Reader in = r.reader();
        centerX = d(in);
        centerZ = d(in);
        size = d(in);
        target = d(in);
        lerpTicks = (long) d(in);
        damageAmount = d(in);
        damageBuffer = d(in);
        warningDistance = (int) d(in);
        warningTicks = (int) d(in);
    }

    private static double d(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    private void push(int field, double a, double b) {
        if (remote) {
            HostCall.call(HostCall.BORDER_SET, rustWorld(), new Wire.Writer().i32(field).i64(Double.doubleToLongBits(a))
                    .i64(Double.doubleToLongBits(b)).toBytes());
        }
    }

    @Override
    public @Nullable World getWorld() {
        return world;
    }

    /** True for a border that belongs to no world. */
    public boolean isVirtual() {
        return world == null;
    }

    /** Shows later changes to a viewer. */
    public void addViewer(Viewer viewer) {
        viewers.add(viewer);
    }

    /** Stops showing changes to a viewer. */
    public void removeViewer(Viewer viewer) {
        viewers.remove(viewer);
    }

    private void changed(int part) {
        for (Viewer viewer : viewers) {
            viewer.show(this, part);
        }
    }

    /** Returns the size the border moves to. */
    public synchronized double lerpTarget() {
        pull();
        return target;
    }

    /** Returns the ticks until the border has its size. */
    public synchronized long lerpTicks() {
        pull();
        return lerpTicks;
    }

    @Override
    public synchronized void reset() {
        setCenter(0, 0);
        setDamageAmount(0.2);
        setDamageBuffer(5);
        setWarningDistance(5);
        setWarningTimeTicks(300);
        setSize(MAX_SIZE);
    }

    @Override
    public synchronized double getSize() {
        pull();
        return size;
    }

    @Override
    public synchronized void setSize(double newSize) {
        checkSize(newSize);
        size = newSize;
        target = newSize;
        lerpTicks = 0;
        push(1, newSize, 0);
        changed(SIZE);
    }

    private static void checkSize(double newSize) {
        Preconditions.checkArgument(newSize >= 1 && newSize <= MAX_SIZE, "newSize must be between 1.0 and %s",
                MAX_SIZE);
    }

    @Override
    public synchronized void changeSize(double newSize, long ticks) {
        Preconditions.checkArgument(ticks >= 0 && ticks <= Integer.MAX_VALUE, "ticks must be between 0-%s",
                Integer.MAX_VALUE);
        checkSize(newSize);
        if (ticks == 0) {
            setSize(newSize);
            return;
        }
        // A border without a world never ticks.
        target = newSize;
        lerpTicks = newSize == size ? 0 : ticks;
        push(2, newSize, ticks);
        changed(LERP);
    }

    @Override
    public synchronized Location getCenter() {
        pull();
        return new Location(world, centerX, 0, centerZ);
    }

    @Override
    public synchronized void setCenter(double x, double z) {
        Preconditions.checkArgument(Math.abs(x) <= MAX_CENTER, "x coordinate cannot be outside +- %s", MAX_CENTER);
        Preconditions.checkArgument(Math.abs(z) <= MAX_CENTER, "z coordinate cannot be outside +- %s", MAX_CENTER);
        centerX = x;
        centerZ = z;
        push(0, x, z);
        changed(CENTER);
    }

    @Override
    public void setCenter(Location location) {
        setCenter(location.getX(), location.getZ());
    }

    @Override
    public synchronized double getDamageBuffer() {
        pull();
        return damageBuffer;
    }

    @Override
    public synchronized void setDamageBuffer(double blocks) {
        damageBuffer = blocks;
        push(4, blocks, 0);
    }

    @Override
    public synchronized double getDamageAmount() {
        pull();
        return damageAmount;
    }

    @Override
    public synchronized void setDamageAmount(double damage) {
        damageAmount = damage;
        push(3, damage, 0);
    }

    @Override
    public synchronized int getWarningTimeTicks() {
        pull();
        return warningTicks;
    }

    @Override
    public synchronized void setWarningTimeTicks(int ticks) {
        Preconditions.checkArgument(ticks >= 0, "ticks cannot be lower than 0");
        warningTicks = ticks;
        push(6, ticks, 0);
        changed(WARNING_TIME);
    }

    @Override
    public synchronized int getWarningDistance() {
        pull();
        return warningDistance;
    }

    @Override
    public synchronized void setWarningDistance(int distance) {
        warningDistance = distance;
        push(5, distance, 0);
        changed(WARNING_DISTANCE);
    }

    @Override
    public synchronized boolean isInside(Location location) {
        Preconditions.checkArgument(location != null, "location cannot be null");
        if (world != null && !world.equals(location.getWorld())) {
            return false;
        }
        pull();
        double half = size / 2;
        int x = location.getBlockX();
        int z = location.getBlockZ();
        return x >= bound(centerX - half) && x < bound(centerX + half)
                && z >= bound(centerZ - half) && z < bound(centerZ + half);
    }

    // Sides of a border never leave the world.
    private static double bound(double side) {
        return Math.clamp(side, -MAX_CENTER, MAX_CENTER);
    }

    @Override
    public double getMaxSize() {
        return MAX_SIZE;
    }

    @Override
    public double getMaxCenterCoordinate() {
        return MAX_CENTER;
    }
}
