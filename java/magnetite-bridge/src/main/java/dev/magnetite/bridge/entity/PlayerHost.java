package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** The player entity and client host calls, live in the main window else the last answer. */
public final class PlayerHost {

    /** Record field, remaining fire ticks. */
    public static final int FIRE = 0;
    /** Record field, freeze ticks. */
    public static final int FREEZE = 1;
    /** Record field, air supply. */
    public static final int AIR = 2;
    /** Record field, air supply the player refills to. */
    public static final int MAX_AIR = 3;
    /** Record field, immunity ticks left. */
    public static final int NO_DAMAGE = 4;
    /** Record field, immunity ticks after a full hit. */
    public static final int MAX_NO_DAMAGE = 5;
    /** Record field, the last damage as double bits. */
    public static final int LAST_DAMAGE = 6;
    /** Record field, absorption as double bits. */
    public static final int ABSORPTION = 7;
    /** Record field, flag bits, a write sends the bit shifted left once with the value. */
    public static final int FLAGS = 8;
    /** Record field, visual fire, minus one unset, zero off and one on. */
    public static final int VISUAL_FIRE = 9;
    /** Record field, ticks lived. */
    public static final int TICKS_LIVED = 10;
    /** Record field, portal cooldown ticks. */
    public static final int PORTAL_COOLDOWN = 11;
    /** Record field, arrows in the body. */
    public static final int ARROWS = 12;
    /** Record field, bee stingers in the body. */
    public static final int STINGERS = 13;
    /** Record field, ticks until an arrow falls out. */
    public static final int ARROW_TIMER = 14;
    /** Record field, ticks until a stinger falls out. */
    public static final int STINGER_TIMER = 15;
    /** Record field, the player that counts as the killer, minus one for none. */
    public static final int KILLER = 16;
    /** Record field, body yaw as double bits. */
    public static final int BODY_YAW = 17;
    /** Record field, ticks asleep. */
    public static final int SLEEP_TICKS = 18;
    /** Record field, ticks since the last swing. */
    public static final int ATTACK_TICKER = 19;
    /** Record field, ticks a full swing takes as double bits. */
    public static final int ATTACK_DELAY = 20;
    /** Record field, hand of the item in use, minus one when nothing is in use. */
    public static final int USE_HAND = 21;
    /** Record field, ticks the item has been used. */
    public static final int USE_TICKS = 22;
    /** Record field, ticks left on the item in use. */
    public static final int USE_LEFT = 23;
    /** Record field, enchanting table seed. */
    public static final int ENCHANT_SEED = 24;
    /** Record field, score shown on the death screen. */
    public static final int SCORE = 25;
    /** Record field, experience pickup cooldown. */
    public static final int XP_COOLDOWN = 26;
    /** Record field, warden warning level. */
    public static final int WARDEN_LEVEL = 27;
    /** Record field, warden warning cooldown. */
    public static final int WARDEN_COOLDOWN = 28;
    /** Record field, ticks since the last warden warning. */
    public static final int WARDEN_SINCE = 29;
    /** Record field, regeneration ticks with saturation. */
    public static final int REGEN_SATURATED = 30;
    /** Record field, regeneration ticks without saturation. */
    public static final int REGEN_UNSATURATED = 31;
    /** Record field, starvation ticks. */
    public static final int STARVATION = 32;
    /** Record field, flying fall damage, minus one unset, zero off and one on. */
    public static final int FLYING_FALL = 33;
    /** Record field, the spectator camera, minus one for none. */
    public static final int CAMERA = 34;
    /** Record field, ticks since the last action, a write resets it. */
    public static final int IDLE_TICKS = 35;
    /** Record field, pose id. */
    public static final int POSE = 36;
    /** Record field, tab list order. */
    public static final int LIST_ORDER = 37;
    /** Record field, health scale as double bits, NaN when not scaled. */
    public static final int HEALTH_SCALE = 38;
    /** Record field, fall distance as double bits. */
    public static final int FALL_DISTANCE = 39;
    /** Record field, view distance. */
    public static final int VIEW_DISTANCE = 40;
    /** Record field, simulation distance. */
    public static final int SIM_DISTANCE = 41;
    /** Record field, the ridden entity, minus one for none. */
    public static final int VEHICLE = 42;
    /** Record field, movement keys of the last input. */
    public static final int INPUT = 43;
    /** Longs in a record. */
    public static final int LEN = 44;

    /** Flag, the entity invulnerable flag. */
    public static final long INVULNERABLE = 1;
    /** Flag, the glowing tag. */
    public static final long GLOWING = 1L << 1;
    /** Flag, plugin invisibility. */
    public static final long INVISIBLE = 1L << 2;
    /** Flag, silent. */
    public static final long SILENT = 1L << 3;
    /** Flag, no gravity. */
    public static final long NO_GRAVITY = 1L << 4;
    /** Flag, gliding. */
    public static final long GLIDING = 1L << 5;
    /** Flag, swimming. */
    public static final long SWIMMING = 1L << 6;
    /** Flag, riptiding. */
    public static final long RIPTIDE = 1L << 7;
    /** Flag, in lava. */
    public static final long IN_LAVA = 1L << 8;
    /** Flag, in powder snow. */
    public static final long IN_POWDER_SNOW = 1L << 9;
    /** Flag, burning. */
    public static final long ON_FIRE = 1L << 10;
    /** Flag, may pick up items. */
    public static final long CAN_PICKUP = 1L << 11;
    /** Flag, collides with entities. */
    public static final long COLLIDABLE = 1L << 12;
    /** Flag, dead. */
    public static final long DEAD = 1L << 13;
    /** Flag, custom name visible. */
    public static final long NAME_VISIBLE = 1L << 14;
    /** Flag, the credits were seen. */
    public static final long SEEN_CREDITS = 1L << 15;
    /** Flag, counts for mob spawning. */
    public static final long AFFECTS_SPAWNING = 1L << 16;
    /** Flag, the eyes are in water. */
    public static final long UNDER_WATER = 1L << 17;
    /** Flag, freeze ticks are locked. */
    public static final long FREEZE_LOCKED = 1L << 18;
    /** Flag, touching water. */
    public static final long IN_WATER = 1L << 19;
    /** Flag, the glowing outline shows. */
    public static final long SHOWS_GLOWING = 1L << 20;
    /** Flag, the player shows invisible. */
    public static final long SHOWS_INVISIBLE = 1L << 21;
    /** Flag, rain falls on the player. */
    public static final long IN_RAIN = 1L << 22;
    /** Flag, on a ladder or vine. */
    public static final long CLIMBING = 1L << 23;
    /** Flag, sneaking. */
    public static final long SNEAKING = 1L << 24;
    /** Flag, sprinting. */
    public static final long SPRINTING = 1L << 25;
    /** Flag, the credits are on screen. */
    public static final long WON_GAME = 1L << 26;
    /** The pose stays until a plugin changes it. */
    public static final long FIXED_POSE = 1L << 27;

    static final int READ = 0;
    static final int WRITE = 1;
    static final int NAME_GET = 2;
    static final int NAME_SET = 3;
    static final int COOLDOWN_GET = 4;
    static final int COOLDOWN_SET = 5;
    static final int RESPAWN_GET = 6;
    static final int RESPAWN_SET = 7;
    static final int DEATH_GET = 8;
    static final int DEATH_SET = 9;
    static final int ACTION = 10;
    static final int FIREWORK = 11;
    static final int PASSENGERS = 12;
    static final int TRACKERS = 13;
    static final int SENT_CHUNKS = 14;
    static final int WAYPOINT_GET = 15;
    static final int WAYPOINT_SET = 16;
    static final int SHOULDER_GET = 17;
    static final int SHOULDER_SET = 18;
    static final int SHOULDER_RELEASE = 19;

    /** Action, swing a hand. */
    public static final int ACT_SWING = 0;
    /** Action, heal with a reason. */
    public static final int ACT_HEAL = 1;
    /** Action, drop the held item. */
    public static final int ACT_DROP = 2;
    /** Action, break a block with the held tool. */
    public static final int ACT_BREAK = 3;
    /** Action, attack an entity. */
    public static final int ACT_ATTACK = 4;
    /** Action, sleep in a bed. */
    public static final int ACT_SLEEP = 5;
    /** Action, wake up. */
    public static final int ACT_WAKE = 6;
    /** Action, knockback. */
    public static final int ACT_KNOCKBACK = 7;
    /** Action, hurt animation for everyone tracking. */
    public static final int ACT_HURT_ANIMATION = 8;
    /** Action, entity event for everyone tracking. */
    public static final int ACT_ENTITY_EVENT = 9;
    /** Action, item pickup animation. */
    public static final int ACT_PICKUP_ANIMATION = 10;
    /** Action, start using the item in a hand. */
    public static final int ACT_USE_START = 11;
    /** Action, stop using the item. */
    public static final int ACT_USE_STOP = 12;
    /** Action, finish using the item. */
    public static final int ACT_USE_COMPLETE = 13;
    /** Action, riptide spin. */
    public static final int ACT_RIPTIDE = 14;
    /** Action, wear the item in an equipment slot. */
    public static final int ACT_DAMAGE_ITEM = 15;
    /** Action, show an equipment slot breaking. */
    public static final int ACT_SLOT_BREAK = 16;
    /** Action, open the editor of a sign. */
    public static final int ACT_OPEN_SIGN = 17;
    /** Action, an entity starts riding another. */
    public static final int ACT_MOUNT = 18;
    /** Action, an entity stops riding. */
    public static final int ACT_DISMOUNT = 19;
    /** Action, save the player data now. */
    public static final int ACT_SAVE = 20;
    /** Action, read the saved player data onto the player. */
    public static final int ACT_LOAD = 21;
    /** Action, reset the floating ticks of the flying kick. */
    public static final int ACT_RESET_FLY = 22;

    static final int C_SIGN = 0;
    static final int C_BLOCK_DAMAGE = 1;
    static final int C_EQUIPMENT = 2;
    static final int C_ENTITY_EVENT = 3;
    static final int C_HURT = 4;
    static final int C_EXPERIENCE = 5;
    static final int C_HEALTH = 6;
    static final int C_EFFECT = 7;
    static final int C_EFFECT_REMOVE = 8;
    static final int C_GAME_EVENT = 9;
    static final int C_BLOCK_ENTITY = 10;
    static final int C_MAP = 11;
    static final int C_LISTED = 12;
    static final int C_COMPLETIONS = 13;
    static final int C_BOOK = 14;
    static final int C_SIGN_EDITOR = 15;
    static final int C_TIME = 16;
    static final int C_WEATHER = 17;
    static final int C_LEVEL_EVENT = 18;
    static final int C_DIALOG = 19;
    static final int C_DELETE_MESSAGE = 20;

    private PlayerHost() {
    }

    /** Starts a request of the player entity call. */
    static Wire.Writer request(int id, int op) {
        return new Wire.Writer().i32(id).i32(op);
    }

    /** Makes a player entity call. */
    static HostCall.Result call(Wire.Writer w) {
        return HostCall.call(HostCall.PLAYER_ENTITY, 0, w.toBytes());
    }

    /** Makes a client call, true when the player was there. */
    static boolean client(int id, int op, Wire.Writer body) {
        Wire.Writer w = new Wire.Writer().i32(id).i32(op).raw(body.toBytes());
        return HostCall.call(HostCall.PLAYER_CLIENT, 0, w.toBytes()).ok();
    }

    /** Reads the entity record, or null when it cannot be read now. */
    static long @Nullable [] read(int id) {
        HostCall.Result r = call(request(id, READ));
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

    /** Queues one field write. */
    static void write(int id, int field, long value) {
        call(request(id, WRITE).i32(field).i64(value));
    }

    /** Queues one flag write. */
    static void flag(int id, long bit, boolean on) {
        write(id, FLAGS, bit << 1 | (on ? 1 : 0));
    }

    /** Queues a player action. */
    static void action(int id, int kind, byte[] item, long... args) {
        Wire.Writer w = request(id, ACTION).i32(kind).i32(args.length);
        for (long v : args) {
            w.i64(v);
        }
        call(w.bytes(item));
    }

    /** Reads a list of longs such as entity ids or chunk keys, empty when not readable now. */
    static long[] list(int id, int op) {
        HostCall.Result r = call(request(id, op));
        if (!r.ok()) {
            return new long[0];
        }
        Wire.Reader in = r.reader();
        long[] out = new long[in.i32()];
        for (int i = 0; i < out.length; i++) {
            out[i] = in.i64();
        }
        return out;
    }

    /** Encodes a double as the record does. */
    static long bits(double v) {
        return Double.doubleToLongBits(v);
    }

    /** Decodes a double field. */
    static double dbl(long v) {
        return Double.longBitsToDouble(v);
    }
}
