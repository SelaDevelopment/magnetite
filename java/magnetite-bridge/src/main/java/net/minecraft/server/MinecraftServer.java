// Magnetite's own server object under the Minecraft name. Not Mojang code.
package net.minecraft.server;

import com.mojang.datafixers.DataFixer;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.server.MagnetiteServer;
import dev.magnetite.bridge.vanilla.Generation;
import dev.magnetite.bridge.vanilla.LiveCommands;
import dev.magnetite.bridge.vanilla.LivePlayerList;
import dev.magnetite.bridge.vanilla.LiveServices;
import dev.magnetite.bridge.vanilla.LiveTickRate;
import dev.magnetite.bridge.vanilla.LiveWorldData;
import dev.magnetite.bridge.vanilla.SenderSource;
import dev.magnetite.bridge.vanilla.ServerData;
import dev.magnetite.bridge.vanilla.ServerStorage;
import dev.magnetite.bridge.vanilla.VanillaRuntime;
import io.papermc.paper.adventure.PaperAdventure;
import java.net.InetSocketAddress;
import java.nio.file.Path;
import java.security.KeyPair;
import java.security.SecureRandom;
import java.util.LinkedHashSet;
import java.util.Set;
import java.util.concurrent.TimeUnit;
import net.minecraft.commands.CommandSource;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.RegistryAccess;
import net.minecraft.network.Connection;
import net.minecraft.network.ServerConnectionDetails;
import net.minecraft.network.chat.ChatDecorator;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.network.ServerConnectionListener;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.permissions.PermissionLevel;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.PlayerList;
import net.minecraft.util.crypto.SessionKeyExchange;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.debug.ServerDebugSubscribers;
import net.minecraft.util.thread.ReentrantBlockableEventLoop;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.crafting.RecipeManager;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.gamerules.GameRules;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.level.storage.LevelResource;
import net.minecraft.world.level.storage.SavedDataStorage;
import net.minecraft.world.level.storage.WorldData;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.World;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.CraftWorld;
import org.jspecify.annotations.Nullable;

/** The server object packet plugins start from. */
public abstract class MinecraftServer extends ReentrantBlockableEventLoop<TickTask>
        implements CommandSource, ServerInfo {

    /** The current server tick. */
    public static volatile int currentTick;

    /** The Bukkit server. */
    public final CraftServer server;
    private final ServerConnectionListener connection;
    /** When the next tick is due. Plugins push it back during long work. */
    private long nextTickTimeNanos = System.nanoTime();
    private volatile @Nullable StructureTemplateManager structures;
    private volatile @Nullable ServerScoreboard scoreboard;
    private volatile @Nullable ServerDebugSubscribers debugSubscribers;
    private volatile @Nullable Commands commands;
    private final ServerData data = new ServerData();
    private final WorldData worldData = new LiveWorldData();
    private final ServerTickRateManager tickRate = LiveTickRate.make();
    private volatile @Nullable PlayerList players;
    private volatile @Nullable SavedDataStorage storage;
    /** The account services. Plugins may put others in place. */
    protected volatile Services services = LiveServices.create();

    /** Creates the server object. */
    protected MinecraftServer(CraftServer server) {
        super("Server", false);
        this.server = server;
        String ip = server.getIp();
        int port = server.getPort();
        this.connection = new ServerConnectionListener(
                ip.isEmpty() ? new InetSocketAddress(port) : new InetSocketAddress(ip, port));
    }

    /** Returns the running server. */
    public static MinecraftServer getServer() {
        if (Bukkit.getServer() instanceof CraftServer craft) {
            return craft.getServer();
        }
        throw new IllegalStateException("The server is not running");
    }

    /** Returns the listener that holds the listening channels and the open connections. */
    public ServerConnectionListener getConnection() {
        return connection;
    }

    /** Returns what starts the key exchange of a login. */
    public SessionKeyExchange.ServerSideFactory connectionPeerFactory() {
        return LoginKeys.PEERS;
    }

    /** Returns the keys of the server for logins that plugins run. */
    public KeyPair getKeyPair() {
        return LoginKeys.PAIR;
    }

    /** Returns the account services. */
    public Services services() {
        return services;
    }

    /** Returns the registries clients get. */
    public RegistryAccess.Frozen registryAccess() {
        return VanillaRuntime.registries();
    }

    /** Returns what updates data of older versions. */
    public DataFixer getFixerUpper() {
        return DataFixers.getDataFixer();
    }

    /** Returns every registry of the server by layer. */
    public LayeredRegistryAccess<RegistryLayer> registries() {
        return data.layers();
    }

    /** Returns the registries that data packs fill. */
    public ReloadableServerRegistries.Holder reloadableRegistries() {
        return data.loaded().fullRegistries();
    }

    /** Returns the data of Mojang's jar. */
    public ResourceManager getResourceManager() {
        return ServerData.resources();
    }

    /** Returns the recipes of the game, its data packs and plugins. */
    public RecipeManager getRecipeManager() {
        return data.recipes();
    }

    /** Returns the advancements of Mojang's jar. */
    public ServerAdvancementManager getAdvancements() {
        return data.loaded().getAdvancements();
    }

    /** Returns the commands. */
    public Commands getCommands() {
        Commands known = commands;
        if (known == null) {
            known = LiveCommands.make();
            commands = known;
        }
        return known;
    }

    /** Returns the command source of the console. */
    public CommandSourceStack createCommandSourceStack() {
        return SenderSource.stack(Bukkit.getConsoleSender());
    }

    /** Returns the players that are online. */
    public PlayerList getPlayerList() {
        PlayerList known = players;
        if (known == null) {
            known = LivePlayerList.of(this);
            players = known;
        }
        return known;
    }

    /** Returns the data of the save. */
    public WorldData getWorldData() {
        return worldData;
    }

    /** Returns the game rules of the main world. */
    public GameRules getGameRules() {
        return overworld().getGameRules();
    }

    /** Returns the tick rate. */
    public ServerTickRateManager tickRateManager() {
        return tickRate;
    }

    /** Returns the level of the main world. */
    public ServerLevel overworld() {
        return ((CraftWorld) Bukkit.getWorlds().getFirst()).getHandle();
    }

    /** Returns the dimensions of the worlds. */
    public Set<ResourceKey<Level>> levelKeys() {
        Set<ResourceKey<Level>> out = new LinkedHashSet<>();
        getAllLevels().forEach(level -> out.add(level.dimension()));
        return out;
    }

    /** Returns where players without a spawn of their own appear. */
    public LevelData.RespawnData getRespawnData() {
        return worldData.overworldData().getRespawnData();
    }

    /** Sets where players without a spawn of their own appear. */
    public void setRespawnData(LevelData.RespawnData spawn) {
        worldData.overworldData().setSpawn(spawn);
    }

    /** Sets the weather of a level. */
    public void setWeatherParameters(ServerLevel level, int clear, int rain, boolean raining, boolean thundering) {
        World world = CraftWorld.of(level);
        world.setStorm(raining);
        world.setThundering(thundering);
        world.setClearWeatherDuration(clear);
        if (raining) {
            world.setWeatherDuration(rain);
        }
        if (thundering) {
            world.setThunderDuration(rain);
        }
    }

    /** Returns how many players are online. */
    @Override
    public int getPlayerCount() {
        return Bukkit.getOnlinePlayers().size();
    }

    /** Returns how many players may be online. */
    @Override
    public int getMaxPlayers() {
        return Bukkit.getMaxPlayers();
    }

    /** Returns the names of the players that are online. */
    public String[] getPlayerNames() {
        return getPlayerList().getPlayerNamesArray();
    }

    /** Returns the text of the server list. */
    @Override
    @SuppressWarnings("deprecation")
    public String getMotd() {
        return server.getMotd();
    }

    /** Sets the text of the server list. */
    @SuppressWarnings("deprecation")
    public void setMotd(String motd) {
        server.setMotd(motd);
    }

    /** Returns the text of the server list. */
    public net.kyori.adventure.text.Component motd() {
        return server.motd();
    }

    /** Sets the text of the server list. */
    public void motd(net.kyori.adventure.text.Component motd) {
        server.motd(motd);
    }

    @Override
    public boolean acceptsConnection(Connection connection, ServerConnectionDetails details) {
        return true;
    }

    /** Returns the port. */
    public int getPort() {
        return server.getPort();
    }

    /** Returns the address the server listens on. */
    public String getLocalIp() {
        return server.getIp();
    }

    /** Returns the Minecraft version. */
    @Override
    public String getServerVersion() {
        return server.getMinecraftVersion();
    }

    /** Returns the name of the server software. */
    public String getServerModName() {
        return server.getName();
    }

    /** Returns the folder of the server. */
    public Path getServerDirectory() {
        return server.getWorldContainer().toPath();
    }

    /** Returns a file or folder of the main world. */
    public Path getWorldPath(LevelResource place) {
        return server.getLevelDirectory().resolve(place.id());
    }

    /** Returns the data plugins share with the server. */
    public SavedDataStorage getDataStorage() {
        SavedDataStorage known = storage;
        if (known == null) {
            known = new ServerStorage(getWorldPath(LevelResource.DATA));
            storage = known;
        }
        return known;
    }

    /** Returns what plugins make of a chat message. */
    public ChatDecorator getChatDecorator() {
        return (player, message) -> PaperAdventure.asVanilla(((MagnetiteServer) server).decorateChat(
                player == null ? null : player.getBukkitEntity(), PaperAdventure.asAdventure(message)));
    }

    /** Returns what an account may do. */
    public LevelBasedPermissionSet getProfilePermissions(NameAndId who) {
        return getPlayerList().isOp(who) ? operatorUserPermissions()
                : LevelBasedPermissionSet.forLevel(PermissionLevel.ALL);
    }

    /** Returns what operators may do. */
    public LevelBasedPermissionSet operatorUserPermissions() {
        return LevelBasedPermissionSet.OWNER;
    }

    /** Tells whether the spawn protection keeps a player from changing a block. */
    public boolean isUnderSpawnProtection(ServerLevel level, BlockPos pos, Player player) {
        int radius = server.getSpawnRadius();
        BlockPos spawn = getRespawnData().pos();
        return radius > 0 && level.dimension() == Level.OVERWORLD && !server.getOperators().isEmpty()
                && !getPlayerList().isOp(player.nameAndId())
                && Math.max(Math.abs(pos.getX() - spawn.getX()), Math.abs(pos.getZ() - spawn.getZ())) <= radius;
    }

    /** Tells whether players on other computers can join. */
    public boolean isPublished() {
        return true;
    }

    /** Tells whether the server runs without a game window. */
    public boolean isDedicatedServer() {
        return true;
    }

    /** Tells whether the worlds run. */
    public boolean isReady() {
        return true;
    }

    /** Tells whether an account owns a single player world. */
    public boolean isSingleplayerOwner(NameAndId who) {
        return false;
    }

    /** Returns a file in the folder of the server. */
    public Path getFile(String name) {
        return getServerDirectory().resolve(name);
    }

    /** Returns how long the last ticks took. */
    public long[] getTickTimesNanos() {
        return server.getTickTimes();
    }

    /** Returns how long a tick takes on average. */
    public long getAverageTickTimeNanos() {
        return (long) (server.getAverageTickTime() * TimeUnit.MILLISECONDS.toNanos(1));
    }

    /** Returns how many milliseconds a tick takes on average. */
    public float getCurrentSmoothedTickTime() {
        return (float) server.getAverageTickTime();
    }

    /** Returns the ticks per second of the last minutes. */
    public double[] getTPS() {
        return server.getTPS();
    }

    /** Returns the default game mode. */
    public GameType getDefaultGameType() {
        return worldData.getGameType();
    }

    /** Sets the default game mode. */
    public void setDefaultGameType(GameType type) {
        worldData.setGameType(type);
    }

    /** Tells whether death ends the game. */
    public boolean isHardcore() {
        return server.isHardcore();
    }

    /** Tells whether players need a bought account. */
    public boolean usesAuthentication() {
        return server.getOnlineMode();
    }

    /** Tells whether players may fly in survival. */
    public boolean allowFlight() {
        return server.getAllowFlight();
    }

    /** Tells whether a list says who may join. */
    public boolean isUsingWhitelist() {
        return server.hasWhitelist();
    }

    /** Sets whether a list says who may join. */
    public void setUsingWhitelist(boolean use) {
        server.setWhitelist(use);
    }

    /** Tells whether players that leave the list have to go. */
    public boolean isEnforceWhitelist() {
        return server.isWhitelistEnforced();
    }

    /** Sets whether players that leave the list have to go. */
    public void setEnforceWhitelist(boolean enforce) {
        server.setWhitelistEnforced(enforce);
    }

    /** Returns after how many minutes idle players have to go. */
    public int playerIdleTimeout() {
        return server.getIdleTimeout();
    }

    /** Sets after how many minutes idle players have to go. */
    public void setPlayerIdleTimeout(int minutes) {
        server.setIdleTimeout(minutes);
    }

    /** Tells whether a player joined from the same program. */
    public boolean isSingleplayer() {
        return false;
    }

    /** Stops the server. */
    public void halt(boolean wait) {
        server.shutdown();
    }

    /** Tells whether the server has stopped. */
    public boolean isStopped() {
        return !isRunning();
    }

    @Override
    public void sendSystemMessage(Component message) {
        server.getConsoleSender().sendMessage(PaperAdventure.asAdventure(message));
    }

    @Override
    public boolean acceptsSuccess() {
        return true;
    }

    @Override
    public boolean acceptsFailure() {
        return true;
    }

    @Override
    public boolean shouldInformAdmins() {
        return true;
    }

    /** Returns when the next tick is due. */
    public long getNextTickTime() {
        return nextTickTimeNanos;
    }

    /** Returns the structure templates of the server. */
    public StructureTemplateManager getStructureManager() {
        StructureTemplateManager known = structures;
        if (known == null) {
            known = Generation.templates(this);
            structures = known;
        }
        return known;
    }

    /** Returns the structure templates. */
    public StructureTemplateManager getStructureTemplateManager() {
        return getStructureManager();
    }

    /** Returns the level of a dimension. */
    public @Nullable ServerLevel getLevel(ResourceKey<Level> dimension) {
        Identifier id = dimension.identifier();
        return Bukkit.getWorld(new NamespacedKey(id.getNamespace(), id.getPath())) instanceof CraftWorld world
                ? world.getHandle() : null;
    }

    /** Returns the level of every world. */
    public Iterable<ServerLevel> getAllLevels() {
        return Bukkit.getWorlds().stream().map(world -> ((CraftWorld) world).getHandle()).toList();
    }

    /** Returns the scoreboard of plugin entities. */
    public ServerScoreboard getScoreboard() {
        ServerScoreboard known = scoreboard;
        if (known == null) {
            known = new ServerScoreboard(this);
            scoreboard = known;
        }
        return known;
    }

    /** Returns who gets debug data. */
    public ServerDebugSubscribers debugSubscribers() {
        ServerDebugSubscribers known = debugSubscribers;
        if (known == null) {
            known = new ServerDebugSubscribers(this);
            debugSubscribers = known;
        }
        return known;
    }

    /** Returns the current server tick. */
    public int getTickCount() {
        return Bukkit.getCurrentTick();
    }

    /** Tells whether the server still runs. */
    public boolean isRunning() {
        return Bukkit.getServer() != null;
    }

    @Override
    public void execute(Runnable task) {
        ServerThread.execute(task);
    }

    @Override
    public TickTask wrapRunnable(Runnable runnable) {
        return new TickTask(getTickCount(), runnable);
    }

    @Override
    protected boolean shouldRun(TickTask task) {
        return true;
    }

    @Override
    protected Thread getRunningThread() {
        return ServerThread.get();
    }

    /** Made when a plugin first asks for it. */
    private static final class LoginKeys {
        private static final long REKEY_MILLIS = TimeUnit.MINUTES.toMillis(1);
        private static final SecureRandom RANDOM = new SecureRandom();
        static final SessionKeyExchange.ServerSideFactory PEERS =
                new SessionKeyExchange.ServerSideFactory(RANDOM, REKEY_MILLIS);
        static final KeyPair PAIR = SessionKeyExchange.createKeyPair(RANDOM);
    }
}
