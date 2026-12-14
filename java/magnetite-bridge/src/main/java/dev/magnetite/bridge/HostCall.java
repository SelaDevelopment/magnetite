package dev.magnetite.bridge;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;

import dev.magnetite.bridge.NativeTable.Slot;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import org.jspecify.annotations.Nullable;

/** The multiplexed ABI 4 host call. */
public final class HostCall {

    /** Reads a game rule by name. */
    public static final int RULE_GET = 1;
    /** Sets a game rule from a name and a value text. */
    public static final int RULE_SET = 2;
    /** Lists the game rules with their kinds. */
    public static final int RULE_LIST = 3;
    /** Reads the world border record. */
    public static final int BORDER_GET = 4;
    /** Writes one world border field. */
    public static final int BORDER_SET = 5;
    /** Reads the slots of a container block. */
    public static final int BLOCK_ITEMS = 6;
    /** Sets one slot of a container block. */
    public static final int BLOCK_SLOT_SET = 7;
    /** Rolls the drops of a block. */
    public static final int BLOCK_DROPS = 8;
    /** Breaks a block with or without drops. */
    public static final int BLOCK_BREAK = 9;
    /** Lists the worlds. */
    public static final int WORLD_LIST = 10;
    /** Creates or loads a world from a world creator. */
    public static final int WORLD_CREATE = 31;
    /** Saves and unloads a world. */
    public static final int WORLD_UNLOAD = 32;
    /** Spawner block calls, the player check and timer restart and an item in its saved form. */
    public static final int SPAWNER = 35;
    /** Reads the world of a player. */
    public static final int PLAYER_WORLD = 11;
    /** Moves a player to a position in a world. */
    public static final int PLAYER_TRAVEL = 12;
    /** Reads the meta record of an item. */
    public static final int ITEM_META_GET = 13;
    /** Applies a meta record to an item. */
    public static final int ITEM_META_SET = 14;
    /** Lists the non player entities of a world. */
    public static final int MOB_LIST = 15;
    /** Reads one non player entity. */
    public static final int MOB_GET = 16;
    /** Writes one field of a non player entity. */
    public static final int MOB_WRITE = 17;
    /** Reads the sound group of a block state. */
    public static final int BLOCK_SOUND = 18;
    /** Reads the collision boxes of a block state. */
    public static final int BLOCK_SHAPE = 19;
    /** Reads the block entity data at a position. */
    public static final int BLOCK_ENTITY_GET = 20;
    /** Writes the block entity data at a position. */
    public static final int BLOCK_ENTITY_SET = 21;
    /** Spawns an entity, from saved data when given, and returns its record. */
    public static final int MOB_SPAWN = 22;
    /** Lists the block entities of a chunk with their saved data. */
    public static final int BLOCK_ENTITY_LIST = 23;
    /** Reads the biome network ids at positions. */
    public static final int BIOME_GET = 24;
    /** Writes biomes, one per block. */
    public static final int BIOME_SET = 25;
    /** Lists a fixed table, the biome names or the blocks with block entities. */
    public static final int TABLE = 26;
    /** Reads the saved data of a non player entity. */
    public static final int MOB_DATA = 27;
    /** Reads the light of a chunk, its heightmaps after a one, or the light at blocks after a two. */
    public static final int LIGHT_GET = 28;
    /** Reads the plugin pipeline id of a player connection, zero when nothing hooked it. */
    public static final int PLAYER_CHANNEL = 30;
    /** Hands an async chat result to Rust. */
    public static final int CHAT_DELIVER = 40;
    /** Reads why a leaving player's connection ended. */
    public static final int QUIT_REASON = 41;
    /** Runs a vanilla command line for a player or the console in the main window. */
    public static final int VANILLA_COMMAND = 42;
    /** Plays, follows or stops a sound for a player or a world. */
    public static final int SOUND = 43;
    /** Spawns particles for a player or a world. */
    public static final int PARTICLE = 44;
    /** Shows fake block states to one player. */
    public static final int BLOCK_CHANGE = 45;
    /** Transfers, cookies and the transferred flag of a player connection. */
    public static final int CONNECTION = 46;
    /** Effects, attributes, damage, velocity and scoreboard tags of any entity. */
    public static final int ENTITY = 47;
    /** Persistent data, recipe book and advancements of a player. */
    public static final int PLAYER_DATA = 48;
    /** Adds, removes and lists server recipes. */
    public static final int RECIPE = 49;
    /** Plugin Brigadier nodes for the client command tree and for signed command checks. */
    public static final int COMMAND_TREE = 50;
    /** Signed command arguments and sending them on as player chat. */
    public static final int SIGNED = 51;
    /** The top level vanilla commands with their level and permission, see VanillaCommands. */
    public static final int VANILLA_COMMANDS = 53;
    /** Plugin chunk generators, the upcall, spawns and vanilla biomes, see GeneratorHost. */
    public static final int GENERATOR = 60;
    /** The raids of a world, listed and changed for the Bukkit raid objects. */
    public static final int RAIDS = 61;
    /** The RCON command running on this thread, its client address and its output. */
    public static final int REMOTE_CONSOLE = 70;
    /** Player entity state, cooldowns, respawn and death spots and player actions, see PlayerHost. */
    public static final int PLAYER_ENTITY = 71;
    /** Packets for one client that change nothing on the server, see PlayerHost. */
    public static final int PLAYER_CLIENT = 72;
    /** Statistics of online and offline players, see Statistics. */
    public static final int STATISTIC = 73;
    /** Saved data of an offline player, its persistent data and saved spots. */
    public static final int OFFLINE_PLAYER = 74;
    /** Item facts, wear, enchanting, the JSON form, component arguments and crafting. */
    public static final int ITEM = 75;
    /** The tick manager, client resources and advancements plugins load. */
    public static final int SERVER = 76;
    /** Hardness, resistance, friction and other facts of every block, see LevelCalls. */
    public static final int BLOCK_FACTS = 85;
    /** Redstone power, break speed, placement, tools, suffocation and climate of a block. */
    public static final int BLOCK_QUERY = 86;
    /** Bone meal and ticks run on a block. */
    public static final int BLOCK_ACT = 87;
    /** Lightning, explosions, level events and game events. */
    public static final int WORLD_ACT = 88;
    /** Forced chunks, plugin tickets, loading, unloading and chunk data. */
    public static final int CHUNK = 89;
    /** The nearest structure or biome. */
    public static final int LOCATE = 90;
    /** Spawn limits and flags, saving and hardcore. */
    public static final int WORLD_SETTINGS = 91;
    /** Mob caps, chunk tick states and relighting for the Paper subcommands. */
    public static final int PAPER_INFO = 100;
    /** Species, riding and projectile properties of a non player entity by name, see MobState. */
    public static final int MOB_STATE = 105;
    /** Properties of a non living entity by name, see ThingState. */
    public static final int THING_STATE = 129;
    /** The slots of a minecart or boat with a chest, read whole or set one at a time. */
    public static final int THING_ITEMS = 130;
    /** Void damage, world distances, generated structures, the legacy table and block shapes. */
    public static final int WORLD_QUERIES = 136;
    /** The dragon fight of an end world. */
    public static final int DRAGON = 137;
    /** Structure templates of the structure manager. */
    public static final int TEMPLATE = 138;
    /** Entity bytes, combat trackers and post effects. */
    public static final int ENTITY_STATE = 139;
    /** Runs a species action of a non player entity in the main window, see MobState. */
    public static final int MOB_ACTION = 125;
    /** Reads or replaces the trade offers of a villager or wandering trader. */
    public static final int MOB_OFFERS = 126;
    /** The inventory slots of a mount, villager, allay, piglin or pillager, read whole or set one at a time. */
    public static final int MOB_ITEMS = 127;

    /** Goal selectors of mobs for the Paper MobGoals API, see MagnetiteMobGoals. */
    public static final int MOB_GOALS = 140;

    /** Data packs of the world for the Paper DatapackManager. */
    public static final int DATAPACK = 141;

    /** Brewing recipes plugins changed, for the PotionBrewer. */
    public static final int BREWING = 142;

    /** Profile properties of a player and the proxy address of its connection. */
    public static final int PLAYER_LINK = 143;

    /** Reads the Rust name cache of usercache.json without a lookup, see NameCache. */
    public static final int PROFILE_CACHE = 145;

    /** Resolves a name, which may wait for the profile service. */
    public static final int PROFILE_LOOKUP = 146;

    /** Fetches the signed profile of a UUID from the session server, see NameCache. */
    public static final int PROFILE_FETCH = 147;

    /** Acts on a connection before its player joins, see ConfiguringConnection. */
    public static final int CONFIGURING = 167;

    /** The open menu of a player for typed menu views, see MenuViews. */
    public static final int MENU_VIEW = 148;
    /** Rolls a loot table, see KeyLootTable. */
    public static final int LOOT = 149;
    /** What block entities do at once, such as a bell that rings, see TileAccess. */
    public static final int TILE_ACT = 151;

    private static final int FIRST_CAPACITY = 4096;

    private HostCall() {
    }

    /** The answer of one call. */
    public record Result(int code, byte[] data) {

        /** Tells whether the call worked. */
        public boolean ok() {
            return code == 0;
        }

        /** Reads the result. */
        public Wire.Reader reader() {
            return new Wire.Reader(data);
        }
    }

    /** Tells whether the bound table has the host call. */
    public static boolean available() {
        return handle() != null;
    }

    private static @Nullable MethodHandle handle() {
        return NativeTable.current().downcallOrNull(Slot.HOST_CALL);
    }

    /** Makes one call. */
    public static Result call(int op, int world, byte[] input) {
        MethodHandle h = handle();
        if (h == null) {
            return new Result(Abi.UNSUPPORTED, new byte[0]);
        }
        int capacity = FIRST_CAPACITY;
        for (int attempt = 0; attempt < 3; attempt++) {
            try (Scratch arena = Scratch.open()) {
                MemorySegment in = input.length == 0 ? arena.allocate(1) : arena.allocateFrom(JAVA_BYTE, input);
                MemorySegment out = arena.allocate(capacity);
                int length = (int) h.invokeExact(op, world, in, input.length, out, capacity);
                if (length < 0) {
                    return new Result(length, new byte[0]);
                }
                if (length <= capacity) {
                    return new Result(0, out.asSlice(0, length).toArray(JAVA_BYTE));
                }
                capacity = length;
            } catch (Error | RuntimeException e) {
                throw e;
            } catch (Throwable t) {
                throw new IllegalStateException("Host call " + op + " failed", t);
            }
        }
        return new Result(-1, new byte[0]);
    }

    /** Makes one call that takes a text and gives a text. */
    public static Result call(int op, int world, String name) {
        return call(op, world, new Wire.Writer().text(name).toBytes());
    }
}
