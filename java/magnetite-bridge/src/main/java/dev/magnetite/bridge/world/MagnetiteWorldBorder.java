package dev.magnetite.bridge.world;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.base.AbstractWorldBorder;
import org.bukkit.Location;
import org.bukkit.World;
import org.jspecify.annotations.Nullable;

/** World border. */
public final class MagnetiteWorldBorder extends AbstractWorldBorder {

    private static final double MAX_SIZE = 59_999_968;
    private static final double MAX_CENTER = 29_999_984;

    private final @Nullable World world;
    private double centerX;
    private double centerZ;
    private double size = MAX_SIZE;
    private double damageBuffer = 5;
    private double damageAmount = 0.2;
    private int warningTime = 15;
    private int warningDistance = 5;
    private final boolean remote;

    /** Creates a border. */
    public MagnetiteWorldBorder(@Nullable World world) {
        this.world = world;
        this.remote = world != null && HostCall.available();
    }

    // The Rust world id, read late because the world builds its border before its own id is set.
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
        d(in);
        d(in);
        damageAmount = d(in);
        damageBuffer = d(in);
        warningDistance = (int) d(in);
        warningTime = (int) d(in) / 20;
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

    @Override
    public synchronized void reset() {
        centerX = 0;
        centerZ = 0;
        size = MAX_SIZE;
        damageBuffer = 5;
        damageAmount = 0.2;
        warningTime = 15;
        warningDistance = 5;
    }

    @Override
    public synchronized double getSize() {
        pull();
        return size;
    }

    @Override
    public synchronized void setSize(double newSize) {
        if (newSize < 1 || newSize > MAX_SIZE) {
            throw new IllegalArgumentException("Border size must be between 1 and " + MAX_SIZE);
        }
        size = newSize;
        push(1, newSize, 0);
    }

    @Override
    public void changeSize(double newSize, long ticks) {
        if (remote) {
            if (newSize < 1 || newSize > MAX_SIZE) {
                throw new IllegalArgumentException("Border size must be between 1 and " + MAX_SIZE);
            }
            push(2, newSize, ticks);
            return;
        }
        setSize(newSize);
    }

    @Override
    public synchronized Location getCenter() {
        pull();
        return new Location(world, centerX, 0, centerZ);
    }

    @Override
    public synchronized void setCenter(double x, double z) {
        if (Math.abs(x) > MAX_CENTER || Math.abs(z) > MAX_CENTER) {
            throw new IllegalArgumentException("Border center is outside the world");
        }
        centerX = x;
        centerZ = z;
        push(0, x, z);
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
        return warningTime * 20;
    }

    @Override
    public synchronized void setWarningTimeTicks(int ticks) {
        warningTime = ticks / 20;
        push(6, ticks, 0);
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
    }

    @Override
    public synchronized boolean isInside(Location location) {
        pull();
        double half = size / 2;
        return location.getX() >= centerX - half && location.getX() < centerX + half
                && location.getZ() >= centerZ - half && location.getZ() < centerZ + half;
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
