package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** The common entity host calls 121 to 124. */
final class EntityHost {

    static final int READ = HostCall.ENTITY_READ;
    static final int WRITE = 122;
    static final int ACT = 123;
    static final int QUERY = HostCall.ENTITY_QUERY;

    // Record fields past the shared player fields.
    static final int HEAD_YAW = 44;
    static final int BOX = 45;
    static final int EYE = 51;
    static final int FORWARD = 52;
    static final int SIDEWAYS = 53;
    static final int NO_ACTION = 54;
    static final int LOOT_SEED = 55;
    static final int PEACEFUL = 56;
    static final int MOB_FLAGS = 57;
    static final int PATH_LEFT = 58;
    static final int FRICTION = 59;
    static final int LEN = 60;

    // Bits of the mob flags field.
    static final long AWARE = 1;
    static final long LEFT_HANDED = 1L << 1;
    static final long AGGRESSIVE = 1L << 2;
    static final long PERSISTENCE_REQUIRED = 1L << 3;
    static final long PERSIST = 1L << 4;
    static final long NO_PHYSICS = 1L << 5;
    static final long JUMPING = 1L << 6;
    static final long FIXED_POSE = 1L << 8;
    static final long USING_ITEM = 1L << 9;
    static final long OFFHAND_USE = 1L << 10;
    static final long LIVING = 1L << 11;
    static final long MOB = 1L << 12;
    static final long NO_AI = 1L << 13;

    // Actions past the shared player actions.
    static final int ROTATE = 23;
    static final int LOOK_AT = 24;
    static final int PATH_STOP = 26;
    static final int PATH_FOLLOW = 27;
    static final int PDC = 28;
    static final int LOOT_TABLE = 29;
    static final int DROP_CHANCE = 30;
    static final int LEASH = 31;
    static final int WAYPOINT = 32;
    static final int PATH_RULE = 33;
    static final int OWN_CLASS = 34;
    static final int STEER = 35;
    static final int JUMP = 36;
    static final int SHOOT = 37;

    // Queries.
    static final int Q_TRACKERS = 0;
    static final int Q_PDC = 1;
    static final int Q_FACTS = 2;
    static final int Q_PATH = 3;
    static final int Q_FIND_PATH = 4;
    static final int Q_INVULNERABLE_TO = 5;
    static final int Q_DROP_CHANCES = 6;
    static final int Q_WAYPOINT = 7;
    static final int Q_DAYLIGHT = 8;
    static final int Q_DEPARTURE = 9;
    static final int Q_PATH_RULES = 10;
    static final int Q_AS_PARENT = 11;
    static final int Q_HURT_BY = 12;

    private EntityHost() {
    }

    /** Reads the record of an entity. */
    static long @Nullable [] read(int id) {
        HostCall.Result r = Unspawned.ask(READ, new Wire.Writer().i32(id).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        long[] out = new long[LEN];
        for (int i = 0; i < LEN && in.hasMore(); i++) {
            out[i] = in.i64();
        }
        return out;
    }

    /** Writes one field and returns true when the entity took it. */
    static boolean write(int id, int field, long value) {
        return Unspawned.ask(WRITE, new Wire.Writer().i32(id).i32(field).i64(value).toBytes()).ok();
    }

    /** Sets or clears one bit of a flags field. */
    static void flag(int id, int field, long bit, boolean on) {
        write(id, field, bit << 1 | (on ? 1 : 0));
    }

    /** Asks for an action. */
    static void action(int id, int kind, byte[] item, long... args) {
        Wire.Writer w = new Wire.Writer().i32(id).i32(kind).i32(args.length);
        for (long a : args) {
            w.i64(a);
        }
        HostCall.call(ACT, 0, w.bytes(item).toBytes());
    }

    /** Starts a query and returns the writer for its input. */
    static Wire.Writer query(int id, int kind) {
        return new Wire.Writer().i32(id).i32(kind);
    }

    /** Runs a query and returns the answer. */
    static HostCall.Result ask(Wire.Writer w) {
        return Unspawned.ask(QUERY, w.toBytes());
    }

    static long bits(double v) {
        return Double.doubleToLongBits(v);
    }

    static double dbl(long v) {
        return Double.longBitsToDouble(v);
    }
}
