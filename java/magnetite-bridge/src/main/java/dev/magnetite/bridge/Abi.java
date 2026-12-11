package dev.magnetite.bridge;

/** Numbers shared with Rust by the version 2 slots. The ABI document lists them all. */
public final class Abi {

    /** Return code when Rust cannot answer on this thread or in this phase. */
    public static final int NOT_NOW = -2;

    /** Return code when the bound table is version 1 and lacks the slot. */
    public static final int UNSUPPORTED = -3;

    /** Player state field, game mode id. */
    public static final int STATE_GAME_MODE = 0;
    /** Player state field, previous game mode id or minus one. */
    public static final int STATE_PREVIOUS_GAME_MODE = 1;
    /** Player state field, health as double bits. */
    public static final int STATE_HEALTH = 2;
    /** Player state field, max health as double bits. */
    public static final int STATE_MAX_HEALTH = 3;
    /** Player state field, food level. */
    public static final int STATE_FOOD = 4;
    /** Player state field, saturation as double bits. */
    public static final int STATE_SATURATION = 5;
    /** Player state field, exhaustion as double bits. */
    public static final int STATE_EXHAUSTION = 6;
    /** Player state field, experience level. */
    public static final int STATE_LEVEL = 7;
    /** Player state field, progress to the next level as double bits. */
    public static final int STATE_EXP = 8;
    /** Player state field, total experience. */
    public static final int STATE_TOTAL_EXP = 9;
    /** Player state field, flag bits. */
    public static final int STATE_FLAGS = 10;
    /** Player state field, vanilla walk speed as double bits, half the Bukkit value. */
    public static final int STATE_WALK_SPEED = 11;
    /** Player state field, vanilla fly speed as double bits, half the Bukkit value. */
    public static final int STATE_FLY_SPEED = 12;
    /** Player state field, selected hotbar slot. */
    public static final int STATE_HELD_SLOT = 13;
    /** Player state field, ping in milliseconds. */
    public static final int STATE_PING = 14;
    /** Player state field, client view distance. */
    public static final int STATE_VIEW_DISTANCE = 15;
    /** Write only pseudo field that resends the command tree. */
    public static final int STATE_REFRESH_COMMANDS = 16;
    /** Longs in a player state record. */
    public static final int STATE_LEN = 16;

    /** State flag, may fly. */
    public static final long FLAG_ALLOW_FLIGHT = 1;
    /** State flag, flying. */
    public static final long FLAG_FLYING = 2;
    /** State flag, sneaking. */
    public static final long FLAG_SNEAKING = 4;
    /** State flag, sprinting. */
    public static final long FLAG_SPRINTING = 8;
    /** State flag, on ground. */
    public static final long FLAG_ON_GROUND = 16;
    /** State flag, in water. */
    public static final long FLAG_IN_WATER = 32;
    /** State flag, sleeping. */
    public static final long FLAG_SLEEPING = 64;
    /** State flag, blocking with a shield. */
    public static final long FLAG_BLOCKING = 128;

    /** Client info kind, locale. */
    public static final int INFO_LOCALE = 0;
    /** Client info kind, client brand. */
    public static final int INFO_BRAND = 1;
    /** Client info kind, virtual host as host and port. */
    public static final int INFO_VIRTUAL_HOST = 2;
    /** Client info kind, view distance the client sent. */
    public static final int INFO_VIEW_DISTANCE = 3;
    /** Client info kind, chat visibility id. */
    public static final int INFO_CHAT_VISIBILITY = 4;
    /** Client info kind, chat colors as one or zero. */
    public static final int INFO_CHAT_COLORS = 5;
    /** Client info kind, skin layer mask. */
    public static final int INFO_SKIN_PARTS = 6;
    /** Client info kind, main hand, zero left and one right. */
    public static final int INFO_MAIN_HAND = 7;
    /** Client info kind, text filtering as one or zero. */
    public static final int INFO_TEXT_FILTERING = 8;
    /** Client info kind, shown in server listings as one or zero. */
    public static final int INFO_ALLOW_LISTINGS = 9;
    /** Client info kind, particle setting id. */
    public static final int INFO_PARTICLES = 10;

    /** UI kind, action bar JSON. */
    public static final int UI_ACTION_BAR = 0;
    /** UI kind, title JSON. */
    public static final int UI_TITLE = 1;
    /** UI kind, subtitle JSON. */
    public static final int UI_SUBTITLE = 2;
    /** UI kind, fade in, stay and fade out ticks as three ints. */
    public static final int UI_TIMES = 3;
    /** UI kind, hides the title. */
    public static final int UI_CLEAR = 4;
    /** UI kind, tab list header JSON. */
    public static final int UI_HEADER = 5;
    /** UI kind, tab list footer JSON. */
    public static final int UI_FOOTER = 6;
    /** UI kind, tab list name of this player as JSON, empty resets it. */
    public static final int UI_LIST_NAME = 7;
    /** UI kind, boss bar record. */
    public static final int UI_BOSS_BAR = 8;
    /** UI kind, hides the title and resets its times. */
    public static final int UI_RESET = 9;
    /** UI kind, resource pack offer as id, url, hash, required flag and prompt JSON or empty. */
    public static final int UI_PACK_PUSH = 10;
    /** UI kind, resource pack removal as a flag and the id when the flag is set. */
    public static final int UI_PACK_POP = 11;
    /** UI kind, server links as a count, then a type id or minus one, a label JSON and a url. */
    public static final int UI_LINKS = 12;
    /** UI kind, crash report details as a count and key and value texts. */
    public static final int UI_REPORT_DETAILS = 13;

    /** Boss bar operation, add. */
    public static final int BAR_ADD = 0;
    /** Boss bar operation, remove. */
    public static final int BAR_REMOVE = 1;
    /** Boss bar operation, progress. */
    public static final int BAR_PROGRESS = 2;
    /** Boss bar operation, name. */
    public static final int BAR_NAME = 3;
    /** Boss bar operation, color and overlay. */
    public static final int BAR_STYLE = 4;
    /** Boss bar operation, flag bits. */
    public static final int BAR_FLAGS = 5;

    /** Scoreboard op, objective add. */
    public static final int SB_OBJECTIVE_ADD = 0;
    /** Scoreboard op, objective remove. */
    public static final int SB_OBJECTIVE_REMOVE = 1;
    /** Scoreboard op, objective update. */
    public static final int SB_OBJECTIVE_UPDATE = 2;
    /** Scoreboard op, display slot. */
    public static final int SB_DISPLAY = 3;
    /** Scoreboard op, score set. */
    public static final int SB_SCORE_SET = 4;
    /** Scoreboard op, score reset. */
    public static final int SB_SCORE_RESET = 5;
    /** Scoreboard op, team add. */
    public static final int SB_TEAM_ADD = 6;
    /** Scoreboard op, team remove. */
    public static final int SB_TEAM_REMOVE = 7;
    /** Scoreboard op, team update. */
    public static final int SB_TEAM_UPDATE = 8;
    /** Scoreboard op, team join. */
    public static final int SB_TEAM_JOIN = 9;
    /** Scoreboard op, team leave. */
    public static final int SB_TEAM_LEAVE = 10;

    /** Container, the player inventory in vanilla slot order. */
    public static final int CONTAINER_PLAYER = 0;
    /** Container, the ender chest. */
    public static final int CONTAINER_ENDER_CHEST = 1;
    /** Container, the open menu. */
    public static final int CONTAINER_MENU = 2;
    /** Container, the cursor. */
    public static final int CONTAINER_CURSOR = 3;

    /** World info field, full time. */
    public static final int WORLD_FULL_TIME = 0;
    /** World info field, day time. */
    public static final int WORLD_DAY_TIME = 1;
    /** World info field, weather bits, 1 rain and 2 thunder. */
    public static final int WORLD_WEATHER = 2;
    /** World info field, ticks until the weather changes. */
    public static final int WORLD_WEATHER_DURATION = 3;
    /** World info field, difficulty id. */
    public static final int WORLD_DIFFICULTY = 4;
    /** World info field, spawn x. */
    public static final int WORLD_SPAWN_X = 5;
    /** World info field, spawn y. */
    public static final int WORLD_SPAWN_Y = 6;
    /** World info field, spawn z. */
    public static final int WORLD_SPAWN_Z = 7;
    /** World info field, seed. */
    public static final int WORLD_SEED = 8;
    /** World info field, border center x as double bits. */
    public static final int WORLD_BORDER_X = 9;
    /** World info field, border center z as double bits. */
    public static final int WORLD_BORDER_Z = 10;
    /** World info field, border size as double bits. */
    public static final int WORLD_BORDER_SIZE = 11;
    /** World info field, 1 when the clock is paused. */
    public static final int WORLD_CLOCK_PAUSED = 12;
    /** World info field, spawn yaw as float bits. */
    public static final int WORLD_SPAWN_YAW = 13;
    /** Longs in a world info record. */
    public static final int WORLD_LEN = 16;

    /** Account list, operators. */
    public static final int LIST_OPS = 0;
    /** Account list, whitelist. */
    public static final int LIST_WHITELIST = 1;
    /** Account list, banned players. */
    public static final int LIST_BANNED_PLAYERS = 2;
    /** Account list, banned addresses. */
    public static final int LIST_BANNED_IPS = 3;
    /** Account list edit, add. */
    public static final int LIST_ADD = 0;
    /** Account list edit, remove. */
    public static final int LIST_REMOVE = 1;

    private Abi() {
    }
}
