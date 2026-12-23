package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import org.jspecify.annotations.Nullable;

/** The player entity and client host calls. */
public final class PlayerHost {

    /** Remaining fire ticks. */
    public static final int FIRE = 0;
    /** Freeze ticks. */
    public static final int FREEZE = 1;
    /** Air supply. */
    public static final int AIR = 2;
    /** Air supply the player refills to. */
    public static final int MAX_AIR = 3;
    /** Immunity ticks left. */
    public static final int NO_DAMAGE = 4;
    /** Immunity ticks after a full hit. */
    public static final int MAX_NO_DAMAGE = 5;
    /** The last damage as double bits. */
    public static final int LAST_DAMAGE = 6;
    /** Absorption as double bits. */
    public static final int ABSORPTION = 7;
    /** A write sends the bit shifted left once with the value. */
    public static final int FLAGS = 8;
    /** Visual fire. */
    public static final int VISUAL_FIRE = 9;
    /** Ticks lived. */
    public static final int TICKS_LIVED = 10;
    /** Portal cooldown ticks. */
    public static final int PORTAL_COOLDOWN = 11;
    /** Arrows in the body. */
    public static final int ARROWS = 12;
    /** Bee stingers in the body. */
    public static final int STINGERS = 13;
    /** Ticks until an arrow falls out. */
    public static final int ARROW_TIMER = 14;
    /** Ticks until a stinger falls out. */
    public static final int STINGER_TIMER = 15;
    /** The player that counts as the killer. */
    public static final int KILLER = 16;
    /** Body yaw as double bits. */
    public static final int BODY_YAW = 17;
    /** Ticks asleep. */
    public static final int SLEEP_TICKS = 18;
    /** Ticks since the last swing. */
    public static final int ATTACK_TICKER = 19;
    /** Ticks a full swing takes as double bits. */
    public static final int ATTACK_DELAY = 20;
    /** Hand of the item in use. */
    public static final int USE_HAND = 21;
    /** Ticks the item has been used. */
    public static final int USE_TICKS = 22;
    /** Ticks left on the item in use. */
    public static final int USE_LEFT = 23;
    /** Enchanting table seed. */
    public static final int ENCHANT_SEED = 24;
    /** Score shown on the death screen. */
    public static final int SCORE = 25;
    /** Experience pickup cooldown. */
    public static final int XP_COOLDOWN = 26;
    /** Warden warning level. */
    public static final int WARDEN_LEVEL = 27;
    /** Warden warning cooldown. */
    public static final int WARDEN_COOLDOWN = 28;
    /** Ticks since the last warden warning. */
    public static final int WARDEN_SINCE = 29;
    /** Regeneration ticks with saturation. */
    public static final int REGEN_SATURATED = 30;
    /** Regeneration ticks without saturation. */
    public static final int REGEN_UNSATURATED = 31;
    /** Starvation ticks. */
    public static final int STARVATION = 32;
    /** Flying fall damage. */
    public static final int FLYING_FALL = 33;
    /** The spectator camera. */
    public static final int CAMERA = 34;
    /** Milliseconds since the last action. */
    public static final int IDLE = 35;
    /** Pose id. */
    public static final int POSE = 36;
    /** Tab list order. */
    public static final int LIST_ORDER = 37;
    /** Health scale as double bits. */
    public static final int HEALTH_SCALE = 38;
    /** Fall distance as double bits. */
    public static final int FALL_DISTANCE = 39;
    /** View distance. */
    public static final int VIEW_DISTANCE = 40;
    /** Simulation distance. */
    public static final int SIM_DISTANCE = 41;
    /** The ridden entity. */
    public static final int VEHICLE = 42;
    /** Movement keys of the last input. */
    public static final int INPUT = 43;
    /** Width of the box as double bits. */
    public static final int WIDTH = 44;
    /** Height of the box as double bits. */
    public static final int HEIGHT = 45;
    /** Eye height as double bits. */
    public static final int EYE = 46;
    /** Longs in a record. */
    public static final int LEN = 47;

    /** The entity invulnerable flag. */
    public static final long INVULNERABLE = 1;
    /** The glowing tag. */
    public static final long GLOWING = 1L << 1;
    /** Plugin invisibility. */
    public static final long INVISIBLE = 1L << 2;
    /** Silent. */
    public static final long SILENT = 1L << 3;
    /** Flag. */
    public static final long NO_GRAVITY = 1L << 4;
    /** Gliding. */
    public static final long GLIDING = 1L << 5;
    /** Swimming. */
    public static final long SWIMMING = 1L << 6;
    /** Riptiding. */
    public static final long RIPTIDE = 1L << 7;
    /** Flag. */
    public static final long IN_LAVA = 1L << 8;
    /** Flag. */
    public static final long IN_POWDER_SNOW = 1L << 9;
    /** Burning. */
    public static final long ON_FIRE = 1L << 10;
    /** May pick up items. */
    public static final long CAN_PICKUP = 1L << 11;
    /** Collides with entities. */
    public static final long COLLIDABLE = 1L << 12;
    /** Dead. */
    public static final long DEAD = 1L << 13;
    /** Custom name visible. */
    public static final long NAME_VISIBLE = 1L << 14;
    /** The credits were seen. */
    public static final long SEEN_CREDITS = 1L << 15;
    /** Counts for mob spawning. */
    public static final long AFFECTS_SPAWNING = 1L << 16;
    /** The eyes are in water. */
    public static final long UNDER_WATER = 1L << 17;
    /** Freeze ticks are locked. */
    public static final long FREEZE_LOCKED = 1L << 18;
    /** Touching water. */
    public static final long IN_WATER = 1L << 19;
    /** The glowing outline shows. */
    public static final long SHOWS_GLOWING = 1L << 20;
    /** The player shows invisible. */
    public static final long SHOWS_INVISIBLE = 1L << 21;
    /** Rain falls on the player. */
    public static final long IN_RAIN = 1L << 22;
    /** Flag. */
    public static final long CLIMBING = 1L << 23;
    /** Sneaking. */
    public static final long SNEAKING = 1L << 24;
    /** Sprinting. */
    public static final long SPRINTING = 1L << 25;
    /** The credits are on screen. */
    public static final long WON_GAME = 1L << 26;
    /** The pose stays until a plugin changes it. */
    public static final long FIXED_POSE = 1L << 27;
    /** Counts as asleep while somebody else sleeps. */
    public static final long SLEEP_IGNORED = 1L << 28;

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

    /** Swing a hand. */
    public static final int ACT_SWING = 0;
    /** Heal with a reason. */
    public static final int ACT_HEAL = 1;
    /** Drop the held item. */
    public static final int ACT_DROP = 2;
    /** Break a block with the held tool. */
    public static final int ACT_BREAK = 3;
    /** Attack an entity. */
    public static final int ACT_ATTACK = 4;
    /** Sleep in a bed. */
    public static final int ACT_SLEEP = 5;
    /** Wake up. */
    public static final int ACT_WAKE = 6;
    /** Knockback. */
    public static final int ACT_KNOCKBACK = 7;
    /** Hurt animation for everyone tracking. */
    public static final int ACT_HURT_ANIMATION = 8;
    /** Entity event for everyone tracking. */
    public static final int ACT_ENTITY_EVENT = 9;
    /** Item pickup animation. */
    public static final int ACT_PICKUP_ANIMATION = 10;
    /** Start using the item in a hand. */
    public static final int ACT_USE_START = 11;
    /** Stop using the item. */
    public static final int ACT_USE_STOP = 12;
    /** Finish using the item. */
    public static final int ACT_USE_COMPLETE = 13;
    /** Riptide spin. */
    public static final int ACT_RIPTIDE = 14;
    /** Wear the item in an equipment slot. */
    public static final int ACT_DAMAGE_ITEM = 15;
    /** Show an equipment slot breaking. */
    public static final int ACT_SLOT_BREAK = 16;
    /** Open the editor of a sign. */
    public static final int ACT_OPEN_SIGN = 17;
    /** An entity starts riding another. */
    public static final int ACT_MOUNT = 18;
    /** An entity stops riding. */
    public static final int ACT_DISMOUNT = 19;
    /** Save the player data now. */
    public static final int ACT_SAVE = 20;
    /** Action. */
    public static final int ACT_LOAD = 21;
    /** Reset the floating ticks of the flying kick. */
    public static final int ACT_RESET_FLY = 22;
    /** Player action. */
    public static final int ACT_RESPAWN = 23;
    /** Sends the open menu to the client again. */
    public static final int ACT_REFRESH_MENU = 24;
    /** Sends the client what it forgets in a respawn. */
    public static final int ACT_RESEND = 25;
    /** Resends health, food, experience, attributes and effects. */
    public static final int RESEND_HEALTH = 0;
    /** Resends the inventory and the health. */
    public static final int RESEND_ITEMS = 1;
    /** Resends the time, weather and border of the world. */
    public static final int RESEND_WORLD = 2;
    /** Resends what the player may do. */
    public static final int RESEND_ABILITIES = 3;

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
    static final int C_BORDER = 21;
    static final int C_COMPASS = 22;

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

    /** Makes a player entity call that only reads. */
    static HostCall.Result ask(Wire.Writer w) {
        return HostCall.ask(HostCall.PLAYER_ENTITY, 0, w.toBytes());
    }

    /** Makes a client call. */
    static boolean client(int id, int op, Wire.Writer body) {
        Wire.Writer w = new Wire.Writer().i32(id).i32(op).raw(body.toBytes());
        return HostCall.call(HostCall.PLAYER_CLIENT, 0, w.toBytes()).ok();
    }

    /** Reads the entity record. */
    static long @Nullable [] read(int id) {
        HostCall.Result r = ask(request(id, READ));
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

    /** Reads a list of longs such as entity ids or chunk keys. */
    static long[] list(int id, int op) {
        HostCall.Result r = ask(request(id, op));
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
