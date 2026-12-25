package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** The controls of a mob in Rust. The numbers of a path start with the next node and whether it reaches. */
public record MobControls(int id) {

    private static final byte[] NONE = new byte[0];
    // Numbers of a path before its nodes.
    private static final int HEAD = 5;

    /** Who hurt a mob last and when. */
    public record Hit(int by, long tick) {
    }

    static int @Nullable [] numbers(HostCall.Result r) {
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        int[] raw = new int[in.i32()];
        for (int i = 0; i < raw.length; i++) {
            raw[i] = in.i32();
        }
        return raw.length <= HEAD ? null : raw;
    }

    /** Returns the path the mob walks. */
    public int @Nullable [] path() {
        return numbers(EntityHost.ask(EntityHost.query(id, EntityHost.Q_PATH)));
    }

    /** Plans a path to a block or an entity without walking it. */
    public int @Nullable [] plan(int x, int y, int z, int reach, int target) {
        return numbers(EntityHost.ask(EntityHost.query(id, EntityHost.Q_FIND_PATH).i32(x).i32(y).i32(z).i32(reach)
                .i32(target)));
    }

    /** Walks a path. */
    public void follow(int[] path, double speed) {
        long[] args = new long[1 + path.length];
        args[0] = EntityHost.bits(speed);
        for (int i = 0; i < path.length; i++) {
            args[i + 1] = path[i];
        }
        EntityHost.action(id, EntityHost.PATH_FOLLOW, NONE, args);
    }

    /** Ends the path it walks. */
    public void stop() {
        EntityHost.action(id, EntityHost.PATH_STOP, NONE);
    }

    /** Looks at a place. */
    public void look(double x, double y, double z, float turn, float tilt) {
        EntityHost.action(id, EntityHost.LOOK_AT, NONE, EntityHost.bits(x), EntityHost.bits(y), EntityHost.bits(z),
                EntityHost.bits(turn), EntityHost.bits(tilt));
    }

    /** Walks straight to a place. */
    public void steer(double x, double y, double z, double speed) {
        EntityHost.action(id, EntityHost.STEER, NONE, EntityHost.bits(x), EntityHost.bits(y), EntityHost.bits(z),
                EntityHost.bits(speed));
    }

    /** Steps forward and to its left without turning. */
    public void strafe(float forward, float left) {
        EntityHost.action(id, EntityHost.STEER, NONE, EntityHost.bits(forward), EntityHost.bits(left));
    }

    /** Jumps. */
    public void jump() {
        EntityHost.action(id, EntityHost.JUMP, NONE);
    }

    /** Strikes an entity without asking the plugin class. */
    public void strike(Entity target) {
        EntityHost.action(id, PlayerHost.ACT_ATTACK, NONE, target.getEntityId(), 1);
        EntityApis.refresh(target);
    }

    /** Shoots at an entity without asking the plugin class. */
    public void shoot(Entity target, float power) {
        EntityHost.action(id, EntityHost.SHOOT, NONE, target.getEntityId(), EntityHost.bits(power));
    }

    /** Returns who hurt the mob last. */
    public @Nullable Hit hurtBy() {
        HostCall.Result r = EntityHost.ask(EntityHost.query(id, EntityHost.Q_HURT_BY));
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        int by = in.i32();
        return by < 0 ? null : new Hit(by, in.i64());
    }
}
