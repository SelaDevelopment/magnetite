package dev.magnetite.bridge;

/** Numbers shared with Rust by the version 2 slots. The ABI document lists them all. */
public final class Abi {

    /** Return code when Rust cannot answer on this thread or in this phase. */
    public static final int NOT_NOW = -2;

    /** Return code when the bound table is version 1 and lacks the slot. */
    public static final int UNSUPPORTED = -3;

    /** Game mode id. */
    public static final int STATE_GAME_MODE = 0;
    /** Previous game mode id or minus one. */
    public static final int STATE_PREVIOUS_GAME_MODE = 1;
    /** Health as double bits. */
    public static final int STATE_HEALTH = 2;
    /** Max health as double bits. */
    public static final int STATE_MAX_HEALTH = 3;
    /** Food level. */
    public static final int STATE_FOOD = 4;
    /** Saturation as double bits. */
    public static final int STATE_SATURATION = 5;
    /** Exhaustion as double bits. */
    public static final int STATE_EXHAUSTION = 6;
    /** Experience level. */
    public static final int STATE_LEVEL = 7;
    /** Progress to the next level as double bits. */
    public static final int STATE_EXP = 8;
    /** Total experience. */
    public static final int STATE_TOTAL_EXP = 9;
    /** Flag bits. */
    public static final int STATE_FLAGS = 10;
    /** Vanilla walk speed as double bits. */
    public static final int STATE_WALK_SPEED = 11;
    /** Vanilla fly speed as double bits. */
    public static final int STATE_FLY_SPEED = 12;
    /** Selected hotbar slot. */
    public static final int STATE_HELD_SLOT = 13;
    /** Ping in milliseconds. */
    public static final int STATE_PING = 14;
    /** Client view distance. */
    public static final int STATE_VIEW_DISTANCE = 15;
    /** Write only pseudo field that resends the command tree. */
    public static final int STATE_REFRESH_COMMANDS = 16;
    /** Longs in a player state record. */
    public static final int STATE_LEN = 16;

    /** May fly. */
    public static final long FLAG_ALLOW_FLIGHT = 1;
    /** Flying. */
    public static final long FLAG_FLYING = 2;
    /** Sneaking. */
    public static final long FLAG_SNEAKING = 4;
    /** Sprinting. */
    public static final long FLAG_SPRINTING = 8;
    /** State flag. */
    public static final long FLAG_ON_GROUND = 16;
    /** State flag. */
    public static final long FLAG_IN_WATER = 32;
    /** Sleeping. */
    public static final long FLAG_SLEEPING = 64;
    /** Blocking with a shield. */
    public static final long FLAG_BLOCKING = 128;

    /** Client info kind. */
    public static final int INFO_LOCALE = 0;
    /** Client info kind. */
    public static final int INFO_BRAND = 1;
    /** Client info kind, virtual host as host and port. */
    public static final int INFO_VIRTUAL_HOST = 2;
    /** Client info kind. */
    public static final int INFO_VIEW_DISTANCE = 3;
    /** Client info kind. */
    public static final int INFO_CHAT_VISIBILITY = 4;
    /** Client info kind, chat colors as one or zero. */
    public static final int INFO_CHAT_COLORS = 5;
    /** Client info kind. */
    public static final int INFO_SKIN_PARTS = 6;
    /** Client info kind, main hand, zero left and one right. */
    public static final int INFO_MAIN_HAND = 7;
    /** Client info kind, text filtering as one or zero. */
    public static final int INFO_TEXT_FILTERING = 8;
    /** Client info kind. */
    public static final int INFO_ALLOW_LISTINGS = 9;
    /** Client info kind. */
    public static final int INFO_PARTICLES = 10;
    /** Login event result and reason of a refused player. */
    public static final int INFO_REFUSAL = 11;
    /** Plugin channels the client listed before the join. */
    public static final int INFO_CHANNELS = 12;

    /** Action bar JSON. */
    public static final int UI_ACTION_BAR = 0;
    /** Title JSON. */
    public static final int UI_TITLE = 1;
    /** Subtitle JSON. */
    public static final int UI_SUBTITLE = 2;
    /** Fade in, stay and fade out ticks as three ints. */
    public static final int UI_TIMES = 3;
    /** Hides the title. */
    public static final int UI_CLEAR = 4;
    /** Tab list header JSON. */
    public static final int UI_HEADER = 5;
    /** Tab list footer JSON. */
    public static final int UI_FOOTER = 6;
    /** Tab list name of this player as JSON. */
    public static final int UI_LIST_NAME = 7;
    /** Boss bar record. */
    public static final int UI_BOSS_BAR = 8;
    /** Hides the title and resets its times. */
    public static final int UI_RESET = 9;
    /** Resource pack offer as id. */
    public static final int UI_PACK_PUSH = 10;
    /** Resource pack removal as a flag and the id when the flag is set. */
    public static final int UI_PACK_POP = 11;
    /** Server links as a count. */
    public static final int UI_LINKS = 12;
    /** Crash report details as a count and key and value texts. */
    public static final int UI_REPORT_DETAILS = 13;
    /** Tab list header and footer JSON as two byte strings. */
    public static final int UI_TAB_LIST = 14;

    /** Boss bar operation. */
    public static final int BAR_ADD = 0;
    /** Boss bar operation. */
    public static final int BAR_REMOVE = 1;
    /** Boss bar operation. */
    public static final int BAR_PROGRESS = 2;
    /** Boss bar operation. */
    public static final int BAR_NAME = 3;
    /** Boss bar operation, color and overlay. */
    public static final int BAR_STYLE = 4;
    /** Boss bar operation. */
    public static final int BAR_FLAGS = 5;

    /** Objective add. */
    public static final int SB_OBJECTIVE_ADD = 0;
    /** Objective remove. */
    public static final int SB_OBJECTIVE_REMOVE = 1;
    /** Objective update. */
    public static final int SB_OBJECTIVE_UPDATE = 2;
    /** Display slot. */
    public static final int SB_DISPLAY = 3;
    /** Score set. */
    public static final int SB_SCORE_SET = 4;
    /** Score reset. */
    public static final int SB_SCORE_RESET = 5;
    /** Team add. */
    public static final int SB_TEAM_ADD = 6;
    /** Team remove. */
    public static final int SB_TEAM_REMOVE = 7;
    /** Team update. */
    public static final int SB_TEAM_UPDATE = 8;
    /** Team join. */
    public static final int SB_TEAM_JOIN = 9;
    /** Team leave. */
    public static final int SB_TEAM_LEAVE = 10;
    /** Value of a followed criteria. */
    public static final int SB_CRITERIA = 11;

    /** Container. */
    public static final int CONTAINER_PLAYER = 0;
    /** Container. */
    public static final int CONTAINER_ENDER_CHEST = 1;
    /** Container. */
    public static final int CONTAINER_MENU = 2;
    /** Container. */
    public static final int CONTAINER_CURSOR = 3;
    /** The result and the crafting grid of the inventory. */
    public static final int CONTAINER_GRID = 4;

    /** World info field. */
    public static final int WORLD_FULL_TIME = 0;
    /** World info field. */
    public static final int WORLD_DAY_TIME = 1;
    /** World info field, weather bits, 1 rain and 2 thunder. */
    public static final int WORLD_WEATHER = 2;
    /** World info field. */
    public static final int WORLD_WEATHER_DURATION = 3;
    /** World info field. */
    public static final int WORLD_DIFFICULTY = 4;
    /** World info field. */
    public static final int WORLD_SPAWN_X = 5;
    /** World info field. */
    public static final int WORLD_SPAWN_Y = 6;
    /** World info field. */
    public static final int WORLD_SPAWN_Z = 7;
    /** World info field. */
    public static final int WORLD_SEED = 8;
    /** World info field. */
    public static final int WORLD_BORDER_X = 9;
    /** World info field. */
    public static final int WORLD_BORDER_Z = 10;
    /** World info field. */
    public static final int WORLD_BORDER_SIZE = 11;
    /** World info field. */
    public static final int WORLD_CLOCK_PAUSED = 12;
    /** World info field. */
    public static final int WORLD_SPAWN_YAW = 13;
    /** Longs in a world info record. */
    public static final int WORLD_LEN = 16;

    /** Operators. */
    public static final int LIST_OPS = 0;
    /** Whitelist. */
    public static final int LIST_WHITELIST = 1;
    /** Banned players. */
    public static final int LIST_BANNED_PLAYERS = 2;
    /** Banned addresses. */
    public static final int LIST_BANNED_IPS = 3;
    /** Account list edit. */
    public static final int LIST_ADD = 0;
    /** Account list edit. */
    public static final int LIST_REMOVE = 1;

    private Abi() {
    }
}
