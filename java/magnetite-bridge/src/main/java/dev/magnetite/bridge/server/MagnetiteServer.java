package dev.magnetite.bridge.server;

import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.entity.OfflinePlayerStore;
import dev.magnetite.bridge.entity.PlayerMetadataStore;
import java.nio.charset.StandardCharsets;
import dev.magnetite.bridge.inventory.MagnetiteItemFactory;
import io.papermc.paper.registry.RegistryAccess;
import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.world.MagnetiteWorldBorder;
import org.bukkit.WorldBorder;
import dev.magnetite.bridge.scoreboard.MagnetiteCriteria;
import dev.magnetite.bridge.scoreboard.MagnetiteScoreboardManager;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.event.server.ServerLoadEvent;
import org.bukkit.event.world.WorldInitEvent;
import org.bukkit.event.world.WorldLoadEvent;
import org.bukkit.event.world.WorldUnloadEvent;
import dev.magnetite.bridge.world.WorldRecord;
import org.bukkit.help.HelpMap;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.ScoreboardManager;
import java.nio.file.Path;
import dev.magnetite.bridge.registry.EmptyTag;
import dev.magnetite.bridge.registry.MaterialTag;
import org.bukkit.Keyed;
import org.bukkit.NamespacedKey;
import org.bukkit.Tag;
import org.bukkit.Registry;
import org.bukkit.inventory.ItemFactory;
import java.util.Queue;
import java.util.concurrent.Callable;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.Objects;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.GameMode;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.OfflinePlayer;
import org.bukkit.UnsafeValues;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.util.CraftMagicNumbers;
import dev.magnetite.bridge.EventFlags;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.base.AbstractServer;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.PlayerRegistry;
import dev.magnetite.bridge.logging.NativeLogHandler;
import dev.magnetite.bridge.plugin.MagnetitePluginManager;
import dev.magnetite.bridge.plugin.PluginHost;
import dev.magnetite.bridge.scheduler.AsyncPool;
import dev.magnetite.bridge.scheduler.ScheduledTaskQueue;
import dev.magnetite.bridge.scheduler.MagnetiteAsyncScheduler;
import dev.magnetite.bridge.scheduler.MagnetiteGlobalScheduler;
import dev.magnetite.bridge.scheduler.MagnetiteRegionScheduler;
import dev.magnetite.bridge.scheduler.MagnetiteScheduler;
import dev.magnetite.bridge.world.MagnetiteWorld;
import io.papermc.paper.math.Position;
import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.GlobalRegionScheduler;
import io.papermc.paper.threadedregions.scheduler.RegionScheduler;
import io.papermc.paper.ban.BanListType;
import java.io.File;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.BanList;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.Warning;
import org.bukkit.World;
import org.bukkit.command.Command;
import org.bukkit.command.CommandException;
import org.bukkit.command.CommandSender;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.command.PluginCommand;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.entity.Entity;
import org.bukkit.entity.Player;
import org.bukkit.event.server.BroadcastMessageEvent;
import org.bukkit.permissions.Permissible;
import org.bukkit.permissions.Permission;
import org.bukkit.permissions.PermissionDefault;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginLoadOrder;
import org.bukkit.plugin.PluginManager;
import org.bukkit.plugin.ServicesManager;
import org.bukkit.plugin.SimplePluginManager;
import org.bukkit.plugin.SimpleServicesManager;
import org.bukkit.plugin.messaging.Messenger;
import org.bukkit.plugin.messaging.StandardMessenger;
import org.bukkit.scheduler.BukkitScheduler;
import org.jspecify.annotations.Nullable;

/** The Bukkit server, a CraftServer subclass because plugins read the CraftBukkit package. */
@SuppressWarnings({"deprecation", "removal"})
public abstract class MagnetiteServer extends AbstractServer implements PluginHost {

    /** System property naming the plugins folder. */
    public static final String PLUGINS_PROPERTY = "magnetite.plugins";

    /** System property naming the community adapters folder, whose jars load with the plugins. */
    public static final String ADAPTERS_PROPERTY = "magnetite.adapters";

    /** System property holding the player limit reported to plugins. */
    public static final String MAX_PLAYERS_PROPERTY = "magnetite.max-players";

    private final Logger logger = Logger.getLogger(NativeLogHandler.SERVER_LOGGER);
    private final File pluginsFolder;
    // Community adapter jars that extend other plugins, none when Rust names no folder.
    private final @Nullable File adaptersFolder = configuredAdapters();
    // The server folder Rust runs in, which holds the level folder.
    private final File worldContainer = new File(System.getProperty("magnetite.server-dir", "."));
    private final ServerConfig config;
    private final OfflinePlayerStore accounts;
    private final PlayerMetadataStore playerMetadata = new PlayerMetadataStore();
    private final TickStats tickStats = new TickStats();
    private final Queue<Runnable> internalTasks = new ConcurrentLinkedQueue<>();
    private final EventFlags flags;
    private final MagnetiteWorld world;
    // Every world by Rust id, the overworld first.
    private final java.util.concurrent.ConcurrentSkipListMap<Integer, MagnetiteWorld> worldMap =
            new java.util.concurrent.ConcurrentSkipListMap<>();
    private final PlayerRegistry players;
    private final AsyncPool pool = new AsyncPool();
    private final MagnetiteScheduler scheduler;
    private final ScheduledTaskQueue globalQueue;
    private final MagnetiteGlobalScheduler globalScheduler;
    private final MagnetiteRegionScheduler regionScheduler;
    private final MagnetiteAsyncScheduler asyncScheduler;
    private final MagnetitePluginManager pluginManager;
    // What Bukkit hands to plugins. It forwards every call to pluginManager, like on Paper.
    private final SimplePluginManager front;
    private final SimpleServicesManager servicesManager = new SimpleServicesManager();
    private final StandardMessenger messenger = new StandardMessenger();
    private final SimpleCommandMap commandMap;
    private final dev.magnetite.bridge.command.MagnetiteCommands commands;
    private final ChatProcessor chat;
    private final Map<NamespacedKey, KeyedBar> keyedBars = new java.util.concurrent.ConcurrentHashMap<>();
    private final MagnetiteConsole console;
    private final Dispatcher dispatcher;
    private final Spigot spigot = new Spigot() {
        @Override
        public YamlConfiguration getConfig() {
            return new YamlConfiguration();
        }

        @Override
        public YamlConfiguration getBukkitConfig() {
            return new YamlConfiguration();
        }

        @Override
        public YamlConfiguration getSpigotConfig() {
            return new YamlConfiguration();
        }

        @Override
        public YamlConfiguration getPaperConfig() {
            return new YamlConfiguration();
        }

        @Override
        public void broadcast(BaseComponent component) {
            broadcast(new BaseComponent[] {component});
        }

        @Override
        public void broadcast(BaseComponent... components) {
            Native.broadcast(BungeeText.toJson(components));
            logger.info(BaseComponent.toPlainText(components));
        }

        @Override
        public void restart() {
            BuiltInCommands.RestartCommand.restart(MagnetiteServer.this);
        }
    };
    private final MagnetiteScoreboardManager scoreboards = new MagnetiteScoreboardManager();
    private final MagnetiteHelpMap helpMap = new MagnetiteHelpMap(worldContainer);
    // The commands.yml settings, the aliases section feeds the command map.
    private volatile org.bukkit.configuration.file.YamlConfiguration commandsConfig =
            new org.bukkit.configuration.file.YamlConfiguration();
    private volatile int reloadCount;
    // Like Paper, worlds appear only after STARTUP plugins are enabled.
    private volatile boolean worldsLoaded;
    private volatile int maxPlayers;
    private volatile boolean stopping;
    private volatile Component motd;
    private volatile boolean whitelist;
    private volatile boolean whitelistEnforced;
    private volatile GameMode defaultGameMode;
    private volatile int spawnRadius;
    private volatile int idleTimeout;
    private volatile int pauseWhenEmpty;
    private volatile @Nullable World respawnWorld;

    /** Creates the server. Only the CraftServer subclass calls this. */
    @SuppressWarnings("this-escape")
    protected MagnetiteServer(EventFlags flags, File pluginsFolder) {
        long tick = Native.currentTick();
        this.flags = flags;
        this.pluginsFolder = pluginsFolder;
        this.config = new ServerConfig(worldContainer, logger);
        this.maxPlayers = Integer.getInteger(MAX_PLAYERS_PROPERTY, config.integer("max-players", 20));
        this.motd = Text.fromLegacy(config.string("motd", "A Minecraft Server"));
        this.whitelist = config.bool("white-list", false);
        this.whitelistEnforced = config.bool("enforce-whitelist", false);
        this.defaultGameMode = config.gameMode();
        this.spawnRadius = config.integer("spawn-protection", 16);
        this.idleTimeout = config.integer("player-idle-timeout", 0);
        this.pauseWhenEmpty = config.integer("pause-when-empty-seconds", 60);
        this.accounts = new OfflinePlayerStore(this, worldContainer, logger, config.integer("op-permission-level", 4));
        this.world = new MagnetiteWorld(this::onlinePlayers, config, Native::currentTick,
                work -> onServerThread(() -> {
                    work.run();
                    return null;
                }));
        worldMap.put(0, world);
        worldMap.put(1, newWorld(1, "world_nether", "the_nether", World.Environment.NETHER, config));
        worldMap.put(2, newWorld(2, "world_the_end", "the_end", World.Environment.THE_END, config));
        refreshWorlds();
        this.players = new PlayerRegistry(this, world, Native::currentTick, accounts, playerMetadata);
        this.scheduler = new MagnetiteScheduler(tick, pool);
        this.globalQueue = new ScheduledTaskQueue(tick);
        this.globalScheduler = new MagnetiteGlobalScheduler(globalQueue);
        this.regionScheduler = new MagnetiteRegionScheduler(globalQueue);
        this.asyncScheduler = new MagnetiteAsyncScheduler(pool);
        this.commandMap = new SimpleCommandMap(this, new HashMap<>());
        this.commands = new dev.magnetite.bridge.command.MagnetiteCommands(commandMap, logger);
        this.chat = new ChatProcessor(this);
        this.front = new SimplePluginManager(this, commandMap);
        this.pluginManager = new MagnetitePluginManager(this, flags, logger, front);
        front.paperPluginManager = pluginManager;
        this.console = new MagnetiteConsole(this, logger);
        this.dispatcher = new Dispatcher(this);
    }

    /** Creates the server, installs it into Bukkit and enables every plugin. Server thread only. */
    public static MagnetiteServer start(EventFlags flags, File pluginsFolder) {
        MagnetiteServer server = new CraftServer(flags, pluginsFolder);
        Bukkit.setServer(server);
        server.loadCommandsConfig();
        // Warns once at start when Mojang authlib is missing.
        dev.magnetite.bridge.entity.Authlib.present();
        // Mojang's classes start before plugins load, never while a class is being defined.
        dev.magnetite.bridge.VanillaMode.start(server.logger);
        ((CraftServer) server).startConsole();
        for (int id : Native.onlinePlayers()) {
            MagnetitePlayer player = server.players.getOrCreate(id);
            if (player != null) {
                player.joined();
            }
        }
        if (!pluginsFolder.isDirectory() && !pluginsFolder.mkdirs()) {
            server.logger.warning("Could not create plugins folder " + pluginsFolder.getPath());
        }
        File adapters = server.adaptersFolder;
        if (adapters != null && !adapters.isDirectory() && !adapters.mkdirs()) {
            server.logger.warning("Could not create adapters folder " + adapters.getPath());
        }
        // Paper and Spigot commands come before plugins, which only get those labels with a prefix.
        BuiltInCommands.registerBeforePlugins(server);
        server.pluginManager.loadPluginSet(pluginsFolder, adapters);
        server.pluginManager.callOnLoad();
        server.helpMap.initializeGeneralTopics();
        server.pluginManager.enablePlugins(PluginLoadOrder.STARTUP);
        server.loadWorlds();
        server.pluginManager.enablePlugins(PluginLoadOrder.POSTWORLD);
        // Like Paper, plugin owned COMMANDS handlers run once every plugin is enabled.
        server.commands.fire(org.bukkit.plugin.Plugin.class,
                io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause.INITIAL);
        BuiltInCommands.registerAfterPlugins(server);
        server.pluginManager.callEvent(new ServerLoadEvent(ServerLoadEvent.LoadType.STARTUP));
        server.pluginManager.updateEventFlags();
        Plugin[] all = server.pluginManager.getPlugins();
        long adapterCount = java.util.Arrays.stream(all).filter(server.pluginManager::isAdapter).count();
        server.logger.info("Magnetite bridge ready with " + (all.length - adapterCount) + " plugins and "
                + adapterCount + " adapters");
        return server;
    }

    // The adapters folder Rust names, none when the property is missing.
    private static @Nullable File configuredAdapters() {
        String path = System.getProperty(ADAPTERS_PROPERTY, "");
        return path.isEmpty() ? null : new File(path);
    }

    private void loadWorlds() {
        // GameRule must initialize before GameRules, whose rules build on the legacy constants.
        try {
            Class.forName("org.bukkit.GameRule", true, World.class.getClassLoader());
        } catch (ClassNotFoundException | LinkageError e) {
            logger.log(java.util.logging.Level.WARNING, "Could not initialize GameRule", e);
        }
        worldsLoaded = true;
        File bukkitYml = new File(worldContainer, "bukkit.yml");
        for (World w : worlds()) {
            // Like Paper, bukkit.yml may name a plugin generator for the worlds that load at startup.
            dev.magnetite.bridge.generator.WorldGeneration gen = null;
            boolean needsSpawn = false;
            if (HostCall.available() && w instanceof MagnetiteWorld mw) {
                try {
                    gen = dev.magnetite.bridge.generator.GeneratorHost.configured(w, bukkitYml);
                    if (gen != null) {
                        needsSpawn = dev.magnetite.bridge.generator.GeneratorHost.attach(w, mw.rustId(), gen);
                        org.bukkit.generator.ChunkGenerator g = gen.generator();
                        if (g != null) {
                            w.getPopulators().addAll(g.getDefaultPopulators(w));
                        }
                    }
                } catch (RuntimeException e) {
                    logger.log(java.util.logging.Level.SEVERE, "Could not set the generator of " + w.getName(), e);
                }
            }
            pluginManager.callEvent(new WorldInitEvent(w));
            if (gen != null && needsSpawn && w instanceof MagnetiteWorld mw) {
                try {
                    dev.magnetite.bridge.generator.GeneratorHost.spawn(w, mw.rustId(), gen.generator());
                } catch (RuntimeException e) {
                    logger.log(java.util.logging.Level.SEVERE, "Could not set the spawn of " + w.getName(), e);
                }
            }
            pluginManager.callEvent(new WorldLoadEvent(w));
        }
    }

    private MagnetiteWorld newWorld(int id, String name, String path, World.Environment env, ServerConfig config) {
        return new MagnetiteWorld(id, name, NamespacedKey.minecraft(path), env, this::onlinePlayers, config,
                Native::currentTick, work -> onServerThread(() -> {
                    work.run();
                    return null;
                }));
    }

    // The worlds Rust runs, the overworld first.
    private List<World> worlds() {
        return List.copyOf(worldMap.values());
    }

    /** Returns a world by its Rust id, or the overworld for unknown ids. */
    MagnetiteWorld world(int id) {
        MagnetiteWorld w = worldMap.get(id);
        if (w == null && id > 0) {
            refreshWorlds();
            w = worldMap.get(id);
        }
        return w != null ? w : world;
    }

    // Syncs the world list with Rust, keeping the objects of worlds that stay.
    private void refreshWorlds() {
        if (!HostCall.available()) {
            return;
        }
        HostCall.Result r = HostCall.call(HostCall.WORLD_LIST, 0, new byte[0]);
        if (!r.ok()) {
            return;
        }
        java.util.Set<Integer> seen = new java.util.HashSet<>();
        List<MagnetiteWorld> fresh = new java.util.ArrayList<>();
        for (WorldRecord rec : WorldRecord.readAll(r.data())) {
            seen.add(rec.id());
            MagnetiteWorld before = worldMap.get(rec.id());
            MagnetiteWorld now = adopt(rec);
            if (now != before) {
                fresh.add(now);
            }
        }
        worldMap.keySet().removeIf(id -> id != 0 && !seen.contains(id));
        // A world Rust made after startup loads like a new Paper level, init before load.
        if (worldsLoaded && pluginManager != null && isPrimaryThread()) {
            for (MagnetiteWorld w : fresh) {
                pluginManager.callEvent(new WorldInitEvent(w));
                pluginManager.callEvent(new WorldLoadEvent(w));
            }
        }
    }

    // The world object of a record, made new when the id now names another world.
    private MagnetiteWorld adopt(WorldRecord rec) {
        MagnetiteWorld w = rec.id() == 0 ? world : worldMap.get(rec.id());
        if (w == null || !w.getKey().equals(rec.key()) || !w.getName().equals(rec.name())) {
            w = new MagnetiteWorld(rec.id(), rec.name(), rec.key(), rec.environment(), this::onlinePlayers, config,
                    Native::currentTick, work -> onServerThread(() -> {
                        work.run();
                        return null;
                    }));
        }
        w.apply(rec);
        worldMap.put(rec.id(), w);
        return w;
    }

    private Collection<MagnetitePlayer> onlinePlayers() {
        return players.online();
    }

    // The server folder, when Rust named one. Config files are only written there.
    private static boolean ownsServerDir() {
        return System.getProperty("magnetite.server-dir") != null;
    }

    // Reads commands.yml like CraftBukkit, writing the defaults when the file is missing.
    private void loadCommandsConfig() {
        File file = new File(worldContainer, "commands.yml");
        org.bukkit.configuration.file.YamlConfiguration loaded =
                org.bukkit.configuration.file.YamlConfiguration.loadConfiguration(file);
        org.bukkit.configuration.file.YamlConfiguration defaults = new org.bukkit.configuration.file.YamlConfiguration();
        defaults.set("command-block-overrides", List.of());
        defaults.set("ignore-vanilla-permissions", false);
        defaults.set("aliases.icanhasbukkit", List.of("version $1-"));
        loaded.setDefaults(defaults);
        loaded.options().copyDefaults(true);
        loaded.options().setHeader(List.of(
                "This is the commands configuration file for Bukkit.",
                "For documentation on how to make use of this file, check out the Bukkit Wiki at",
                "https://www.spigotmc.org/go/commands-yml"));
        if (!file.exists() && ownsServerDir()) {
            try {
                loaded.save(file);
            } catch (java.io.IOException e) {
                logger.log(Level.SEVERE, "Could not save " + file, e);
            }
        }
        commandsConfig = loaded;
    }

    /** Adds the permissions of permissions.yml like CraftBukkit, creating it if missing. */
    @SuppressWarnings("unchecked")
    void loadCustomPermissions() {
        File file = new File(worldContainer, "permissions.yml");
        if (!file.isFile()) {
            if (ownsServerDir()) {
                try {
                    file.createNewFile();
                } catch (java.io.IOException e) {
                    logger.log(Level.FINE, "Could not create " + file, e);
                }
            }
            return;
        }
        Map<String, Map<String, Object>> perms;
        try (java.io.Reader reader = java.nio.file.Files.newBufferedReader(file.toPath(), StandardCharsets.UTF_8)) {
            Object loaded = new org.yaml.snakeyaml.Yaml().load(reader);
            perms = (Map<String, Map<String, Object>>) loaded;
        } catch (Exception e) {
            logger.log(Level.WARNING, "Server permissions file " + file + " is not valid YAML.", e);
            return;
        }
        if (perms == null) {
            logger.log(Level.INFO, "Server permissions file " + file + " is empty, ignoring it");
            return;
        }
        for (Permission perm : Permission.loadPermissions(perms, "Permission node '%s' in " + file + " is invalid",
                Permission.DEFAULT_PERMISSION)) {
            try {
                pluginManager.addPermission(perm);
            } catch (IllegalArgumentException e) {
                logger.log(Level.SEVERE, "Permission in " + file + " was already defined", e);
            }
        }
    }

    /** Returns the help map with its command index. */
    MagnetiteHelpMap helpIndex() {
        return helpMap;
    }

    /** Queues work for the start of the next tick, like the Paper process queue. */
    void queueInternalTask(Runnable task) {
        internalTasks.add(task);
    }

    /** Stops the server, kicking everyone with a message. */
    void stopWith(Component message) {
        if (!Native.requestShutdown(Text.toJson(message))) {
            logger.warning("A version 1 table cannot stop the server so it keeps running");
        }
    }

    /** Tells whether a bootstrapper registered a COMMANDS handler, so Paper refuses reloads. */
    public boolean blocksPluginReloading() {
        return dev.magnetite.bridge.lifecycle.Lifecycle.hasHandlers(
                io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents.COMMANDS,
                io.papermc.paper.plugin.bootstrap.BootstrapContext.class);
    }

    /** Returns the Brigadier registrar behind LifecycleEvents COMMANDS. */
    public dev.magnetite.bridge.command.MagnetiteCommands commands() {
        return commands;
    }

    /** Returns the upcall dispatcher. */
    public Dispatcher dispatcher() {
        return dispatcher;
    }

    MagnetiteWorld world() {
        return world;
    }

    ChatProcessor chat() {
        return chat;
    }

    PlayerRegistry players() {
        return players;
    }

    MagnetiteScheduler bukkitScheduler() {
        return scheduler;
    }

    ScheduledTaskQueue globalQueue() {
        return globalQueue;
    }

    MagnetitePluginManager plugins() {
        return pluginManager;
    }

    EventFlags flags() {
        return flags;
    }

    TickStats tickStats() {
        return tickStats;
    }

    AsyncPool pool() {
        return pool;
    }

    /** Runs work on the Server thread, inline when already there, else at the next tick. */
    public <T> CompletableFuture<T> onServerThread(Callable<T> work) {
        CompletableFuture<T> future = new CompletableFuture<>();
        Runnable task = () -> {
            try {
                future.complete(work.call());
            } catch (Throwable t) {
                future.completeExceptionally(t);
            }
        };
        if (ServerThread.isCurrent()) {
            task.run();
        } else {
            internalTasks.add(task);
        }
        return future;
    }

    /** Runs bridge work queued from other threads. Server thread only. */
    void runInternalTasks() {
        Runnable task;
        while ((task = internalTasks.poll()) != null) {
            task.run();
        }
    }

    /** Returns the known accounts, operators and whitelist. */
    public OfflinePlayerStore accounts() {
        return accounts;
    }

    /** Returns the server.properties view. */
    public ServerConfig config() {
        return config;
    }

    /** Disables plugins and stops async work. Server thread only. */
    void stop() {
        stopping = true;
        pluginManager.disablePlugins();
        scheduler.cancelAll();
        globalQueue.cancelAll();
        asyncScheduler.cancelAll();
        pool.shutdown(2000);
        chat.shutdown();
        flags.clear();
        logger.info("Magnetite bridge stopped");
    }

    /** Sends a system message to every player through one broadcast downcall and logs it. */
    void broadcastToAll(Component message) {
        Native.broadcast(Text.toJson(message));
        logger.info(Text.toPlain(message));
    }

    // PluginHost

    @Override
    public MagnetiteServer server() {
        return this;
    }

    @Override
    public boolean isStopping() {
        return stopping;
    }

    @Override
    public void releasePlugin(Plugin plugin) {
        scheduler.cancelTasks(plugin);
        globalQueue.cancel(plugin);
        asyncScheduler.cancelTasks(plugin);
        for (MagnetitePlayer player : players.online()) {
            player.entityScheduler().cancel(plugin);
        }
        dev.magnetite.bridge.entity.EntityApis.cancelSchedulers(plugin);
        servicesManager.unregisterAll(plugin);
        messenger.unregisterIncomingPluginChannel(plugin);
        messenger.unregisterOutgoingPluginChannel(plugin);
        // Like Paper, the chunk tickets of a plugin go with it.
        if (dev.magnetite.bridge.HostCall.available()) {
            for (org.bukkit.World world : getWorlds()) {
                world.removePluginChunkTickets(plugin);
            }
        }
    }

    // Vanilla commands run in Rust at the end of the main window. Sender minus two is RCON.
    private boolean dispatchVanilla(CommandSender sender, String line) {
        if (!dev.magnetite.bridge.HostCall.available() || line.isBlank()) {
            return false;
        }
        int id = sender instanceof MagnetitePlayer player ? player.getEntityId()
                : sender instanceof org.bukkit.command.RemoteConsoleCommandSender ? -2 : -1;
        return dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.VANILLA_COMMAND, 0,
                new dev.magnetite.bridge.Wire.Writer().i32(id).text(line).toBytes()).ok();
    }

    @Override
    public void afterBootstrap() {
        // Bootstrap owned COMMANDS handlers run once the bootstrappers are done, like Paper.
        commands.fire(io.papermc.paper.plugin.bootstrap.BootstrapContext.class,
                io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause.INITIAL);
    }

    // Identity

    @Override
    public String getName() {
        return MagnetiteBuildInfo.BRAND;
    }

    @Override
    public String getVersion() {
        return MagnetiteBuildInfo.bridgeVersion() + " (MC: " + MagnetiteBuildInfo.MINECRAFT_VERSION + ")";
    }

    @Override
    public String getBukkitVersion() {
        return MagnetiteBuildInfo.BUKKIT_VERSION;
    }

    @Override
    public String getMinecraftVersion() {
        return MagnetiteBuildInfo.MINECRAFT_VERSION;
    }

    @Override
    public Logger getLogger() {
        return logger;
    }

    @Override
    public Warning.WarningState getWarningState() {
        return Warning.WarningState.DEFAULT;
    }

    @Override
    public File getPluginsFolder() {
        return pluginsFolder;
    }

    @Override
    public File getWorldContainer() {
        return worldContainer;
    }

    @Override
    public String getUpdateFolder() {
        return "update";
    }

    @Override
    public File getUpdateFolderFile() {
        return new File(pluginsFolder, getUpdateFolder());
    }

    @Override
    public Map<String, String[]> getCommandAliases() {
        return BuiltInCommands.aliases(commandsConfig);
    }

    // Ticks and threads

    @Override
    public int getCurrentTick() {
        return (int) Native.currentTick();
    }

    @Override
    public boolean isPrimaryThread() {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isGlobalTickThread() {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(World world, Position position) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(World world, Position position, int squareRadiusChunks) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(Location location) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(Location location, int squareRadiusChunks) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(World world, int chunkX, int chunkZ) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(World world, int chunkX, int chunkZ, int squareRadiusChunks) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(World world, int minChunkX, int minChunkZ, int maxChunkX, int maxChunkZ) {
        return ServerThread.isCurrent();
    }

    @Override
    public boolean isOwnedByCurrentRegion(Entity entity) {
        return ServerThread.isCurrent();
    }

    // Players

    @Override
    public Collection<? extends Player> getOnlinePlayers() {
        return players.online();
    }

    @Override
    public @Nullable Player getPlayer(String name) {
        return players.getByPrefix(name);
    }

    @Override
    public @Nullable Player getPlayerExact(String name) {
        return players.getExact(name);
    }

    @Override
    public @Nullable Player getPlayer(UUID id) {
        return players.get(id);
    }

    @Override
    public @Nullable UUID getPlayerUniqueId(String playerName) {
        Player player = players.getExact(playerName);
        if (player != null) {
            return player.getUniqueId();
        }
        // Like Paper only proxy online mode asks the name cache, which may block on a lookup.
        if (!getServerConfig().isProxyOnlineMode()) {
            return offlineUuid(playerName);
        }
        dev.magnetite.bridge.entity.NameCache.Account found = accounts.resolve(playerName);
        return found == null ? null : found.id();
    }

    private static UUID offlineUuid(String name) {
        return UUID.nameUUIDFromBytes(("OfflinePlayer:" + name).getBytes(StandardCharsets.UTF_8));
    }

    @Override
    public List<Player> matchPlayer(String name) {
        return players.match(name);
    }

    @Override
    public int getMaxPlayers() {
        return maxPlayers;
    }

    @Override
    public void setMaxPlayers(int maxPlayers) {
        this.maxPlayers = maxPlayers;
    }

    @Override
    public Iterable<? extends Audience> audiences() {
        List<Audience> all = new ArrayList<>(players.online());
        all.add(console);
        return all;
    }

    @Override
    public int broadcast(Component message, String permission) {
        Set<CommandSender> recipients = new LinkedHashSet<>();
        boolean everyone = BROADCAST_CHANNEL_USERS.equals(permission);
        if (everyone) {
            recipients.addAll(players.online());
            recipients.add(console);
        } else {
            for (Permissible permissible : pluginManager.getPermissionSubscriptions(permission)) {
                if (permissible instanceof CommandSender sender && permissible.hasPermission(permission)) {
                    recipients.add(sender);
                }
            }
        }
        Component text = message;
        if (BroadcastMessageEvent.getHandlerList().getRegisteredListeners().length > 0) {
            BroadcastMessageEvent event = new BroadcastMessageEvent(!isPrimaryThread(), message, recipients);
            pluginManager.callEvent(event);
            if (event.isCancelled()) {
                return 0;
            }
            text = event.message();
            everyone = false;
        }
        if (everyone) {
            broadcastToAll(text);
        } else {
            for (CommandSender recipient : recipients) {
                recipient.sendMessage(text);
            }
        }
        return recipients.size();
    }

    @Override
    public org.bukkit.block.data.BlockData createBlockData(org.bukkit.Material material) {
        return dev.magnetite.bridge.world.StateBlockData.ofMaterial(material);
    }

    @Override
    public org.bukkit.block.data.BlockData createBlockData(org.bukkit.Material material,
            java.util.function.@Nullable Consumer<? super org.bukkit.block.data.BlockData> consumer) {
        org.bukkit.block.data.BlockData data = createBlockData(material);
        if (consumer != null) {
            consumer.accept(data);
        }
        return data;
    }

    @Override
    public org.bukkit.block.data.BlockData createBlockData(String data) {
        return dev.magnetite.bridge.world.StateBlockData.parse(data);
    }

    @Override
    public org.bukkit.block.data.BlockData createBlockData(org.bukkit.@Nullable Material material, @Nullable String data) {
        if (material == null) {
            return createBlockData(data == null ? "minecraft:air" : data);
        }
        return data == null ? createBlockData(material)
                : dev.magnetite.bridge.world.StateBlockData.parse(material, data);
    }

    // Worlds

    @Override
    public List<World> getWorlds() {
        return worldsLoaded ? worlds() : List.of();
    }

    @Override
    public @Nullable World getWorld(String name) {
        if (worldsLoaded) {
            for (World w : worlds()) {
                if (w.getName().equalsIgnoreCase(name)) {
                    return w;
                }
            }
        }
        return null;
    }

    @Override
    public @Nullable World getWorld(UUID uid) {
        if (worldsLoaded) {
            for (World w : worlds()) {
                if (w.getUID().equals(uid)) {
                    return w;
                }
            }
        }
        return null;
    }

    @Override
    public @Nullable World getWorld(Key worldKey) {
        if (worldsLoaded) {
            for (World w : worlds()) {
                if (w.getKey().equals(worldKey)) {
                    return w;
                }
            }
        }
        return null;
    }

    @Override
    public @Nullable World getRespawnWorld() {
        World chosen = respawnWorld;
        return chosen != null ? chosen : world;
    }

    @Override
    public void setRespawnWorld(@Nullable World world) {
        respawnWorld = world;
    }

    // Services

    @Override
    public PluginManager getPluginManager() {
        return front;
    }

    @Override
    public BukkitScheduler getScheduler() {
        return scheduler;
    }

    @Override
    public GlobalRegionScheduler getGlobalRegionScheduler() {
        return globalScheduler;
    }

    @Override
    public RegionScheduler getRegionScheduler() {
        return regionScheduler;
    }

    @Override
    public AsyncScheduler getAsyncScheduler() {
        return asyncScheduler;
    }

    @Override
    public ServicesManager getServicesManager() {
        return servicesManager;
    }

    @Override
    public Messenger getMessenger() {
        return messenger;
    }

    @Override
    public Set<String> getListeningPluginChannels() {
        return messenger.getIncomingChannels();
    }

    @Override
    public ConsoleCommandSender getConsoleSender() {
        return console;
    }

    @Override
    public org.bukkit.boss.BossBar createBossBar(@Nullable String title, org.bukkit.boss.BarColor color,
            org.bukkit.boss.BarStyle style, org.bukkit.boss.BarFlag... flags) {
        return new MagnetiteBossBar(title, color, style, flags);
    }

    @Override
    public org.bukkit.boss.KeyedBossBar createBossBar(NamespacedKey key, @Nullable String title,
            org.bukkit.boss.BarColor color, org.bukkit.boss.BarStyle style, org.bukkit.boss.BarFlag... flags) {
        KeyedBar bar = new KeyedBar(key, title, color, style, flags);
        if (keyedBars.putIfAbsent(key, bar) != null) {
            throw new IllegalArgumentException("A boss bar with the key " + key + " already exists");
        }
        return bar;
    }

    @Override
    public java.util.Iterator<org.bukkit.boss.KeyedBossBar> getBossBars() {
        return java.util.List.<org.bukkit.boss.KeyedBossBar>copyOf(keyedBars.values()).iterator();
    }

    @Override
    public org.bukkit.boss.@Nullable KeyedBossBar getBossBar(NamespacedKey key) {
        return keyedBars.get(key);
    }

    @Override
    public boolean removeBossBar(NamespacedKey key) {
        KeyedBar bar = keyedBars.remove(key);
        if (bar == null) {
            return false;
        }
        bar.removeAll();
        return true;
    }

    @Override
    public java.util.List<Entity> selectEntities(CommandSender sender, String selector) {
        com.mojang.brigadier.StringReader reader = new com.mojang.brigadier.StringReader(selector);
        try {
            dev.magnetite.bridge.command.Selector parsed = dev.magnetite.bridge.command.Selector.parse(reader);
            if (reader.canRead()) {
                throw new IllegalArgumentException("Could not parse selector " + selector + ", trailing input");
            }
            dev.magnetite.bridge.command.SourceStack source = dev.magnetite.bridge.command.SourceStack.of(sender);
            return new java.util.ArrayList<>(parsed.find(sender, source.location(), source.executor()));
        } catch (com.mojang.brigadier.exceptions.CommandSyntaxException e) {
            throw new IllegalArgumentException("Could not parse selector " + selector + ", " + e.getMessage(), e);
        }
    }

    @Override
    public void sendPluginMessage(Plugin source, String channel, byte[] message) {
        for (MagnetitePlayer player : players.online()) {
            player.sendPluginMessage(source, channel, message);
        }
    }

    @Override
    public CommandSender createCommandSender(java.util.function.Consumer<? super Component> feedback) {
        return new FeedbackSender(this, feedback);
    }

    // Like Paper, a creator for a world that exists returns it, otherwise Rust makes or loads the world.
    @Override
    public @Nullable World createWorld(org.bukkit.WorldCreator creator) {
        if (!worldsLoaded) {
            throw new IllegalStateException("Cannot create additional worlds on STARTUP");
        }
        World byName = getWorld(creator.name());
        World byKey = getWorld(creator.key());
        if (byName != null || byKey != null) {
            if (byName != null && byKey != null && byName != byKey) {
                throw new IllegalArgumentException("World name " + creator.name() + " and key " + creator.key()
                        + " belong to different worlds");
            }
            return byName != null ? byName : byKey;
        }
        // Like Paper, the generator may bring its biome provider and is asked about structures per chunk.
        org.bukkit.generator.ChunkGenerator generator = creator.generator();
        org.bukkit.generator.BiomeProvider provider = creator.biomeProvider();
        dev.magnetite.bridge.generator.CreatorInfo info = dev.magnetite.bridge.generator.CreatorInfo.of(creator);
        if (generator != null && provider == null) {
            provider = generator.getDefaultBiomeProvider(info);
        }
        int flags = dev.magnetite.bridge.generator.GeneratorHost.flags(generator, provider);
        if (flags != 0 && !dev.magnetite.bridge.generator.GeneratorHost.install()) {
            logger.warning("World " + creator.name() + " generates with the vanilla generator, the plugin"
                    + " generator could not be installed");
            generator = null;
            provider = null;
            flags = 0;
        }
        boolean structures = creator.generateStructures();
        byte[] input = new dev.magnetite.bridge.Wire.Writer()
                .text(creator.key().toString())
                .text(creator.name())
                .i32(WorldRecord.code(creator.environment()))
                .i64(creator.seed())
                .text(creator.type().name())
                .text(creator.generatorSettings())
                .i32(structures ? 1 : 0)
                .i32(creator.hardcore() ? 1 : 0)
                .i32(flags)
                .toBytes();
        HostCall.Result r = HostCall.call(HostCall.WORLD_CREATE, 0, input);
        if (r.code() == Abi.NOT_NOW) {
            throw new IllegalStateException("Worlds can only be created on the server thread");
        }
        if (!r.ok()) {
            logger.warning("Could not create world " + creator.name() + ", code " + r.code());
            return null;
        }
        dev.magnetite.bridge.Wire.Reader reader = r.reader();
        MagnetiteWorld created = adopt(WorldRecord.read(reader));
        boolean needsSpawn = reader.hasMore() && reader.i32() != 0;
        if (flags != 0) {
            dev.magnetite.bridge.generator.GeneratorHost.register(created.rustId(),
                    new dev.magnetite.bridge.generator.WorldGeneration(created, generator, provider));
            if (generator != null) {
                created.getPopulators().addAll(generator.getDefaultPopulators(created));
            }
        }
        pluginManager.callEvent(new WorldInitEvent(created));
        if (flags != 0 && needsSpawn) {
            dev.magnetite.bridge.generator.GeneratorHost.spawn(created, created.rustId(), generator);
        }
        pluginManager.callEvent(new WorldLoadEvent(created));
        return created;
    }

    // Loot tables are known by key, enough for block entities and mobs that save one.
    @Override
    public org.bukkit.loot.LootTable getLootTable(NamespacedKey key) {
        return new dev.magnetite.bridge.world.KeyLootTable(key);
    }

    @Override
    @SuppressWarnings("deprecation")
    public org.bukkit.generator.ChunkGenerator.ChunkData createChunkData(World world) {
        return new dev.magnetite.bridge.generator.LegacyChunkData(world.getMinHeight(), world.getMaxHeight());
    }

    @Override
    public boolean unloadWorld(String name, boolean save) {
        World w = getWorld(name);
        return w != null && unloadWorld(w, save);
    }

    // Like Paper, the overworld and worlds with players stay, and a cancelled event keeps the world.
    @Override
    public boolean unloadWorld(World world, boolean save) {
        if (!(world instanceof MagnetiteWorld w) || worldMap.get(w.rustId()) != w || w.rustId() == 0) {
            return false;
        }
        if (!w.getPlayers().isEmpty()) {
            return false;
        }
        if (!new WorldUnloadEvent(w).callEvent()) {
            return false;
        }
        byte[] input = new dev.magnetite.bridge.Wire.Writer().i32(save ? 1 : 0).toBytes();
        HostCall.Result r = HostCall.call(HostCall.WORLD_UNLOAD, w.rustId(), input);
        if (!r.ok()) {
            return false;
        }
        worldMap.remove(w.rustId(), w);
        dev.magnetite.bridge.generator.GeneratorHost.forget(w.rustId());
        return true;
    }

    // Vanilla spawn caps and intervals per category.
    @Override
    public int getSpawnLimit(org.bukkit.entity.SpawnCategory category) {
        return switch (category) {
            case MONSTER -> 70;
            case ANIMAL -> 10;
            case WATER_ANIMAL -> 5;
            case WATER_AMBIENT -> 20;
            case WATER_UNDERGROUND_CREATURE -> 5;
            case AXOLOTL -> 5;
            case AMBIENT -> 15;
            default -> -1;
        };
    }

    @Override
    public int getTicksPerSpawns(org.bukkit.entity.SpawnCategory category) {
        return switch (category) {
            case ANIMAL -> 400;
            case MISC -> -1;
            default -> 1;
        };
    }

    @Override
    public WorldBorder createWorldBorder() {
        return new MagnetiteWorldBorder(null);
    }

    // Scoreboards, inventories and help

    @Override
    public ScoreboardManager getScoreboardManager() {
        return scoreboards;
    }

    @Override
    public Criteria getScoreboardCriteria(String name) {
        return MagnetiteCriteria.of(name);
    }

    @Override
    public HelpMap getHelpMap() {
        return helpMap;
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, InventoryType type) {
        return new MagnetiteInventory(owner, type, type.getDefaultSize(), null);
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, InventoryType type, String title) {
        return new MagnetiteInventory(owner, type, type.getDefaultSize(), Text.fromLegacy(title));
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, InventoryType type, Component title) {
        return new MagnetiteInventory(owner, type, type.getDefaultSize(), title);
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, int size) {
        return chest(owner, size, null);
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, int size, String title) {
        return chest(owner, size, Text.fromLegacy(title));
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, int size, Component title) {
        return chest(owner, size, title);
    }

    private static Inventory chest(@Nullable InventoryHolder owner, int size, @Nullable Component title) {
        if (size < 9 || size > 54 || size % 9 != 0) {
            throw new IllegalArgumentException("Size for custom inventory must be a multiple of 9 between 9 and 54 slots, got "
                    + size);
        }
        return new MagnetiteInventory(owner, InventoryType.CHEST, size, title);
    }

    // Configuration

    @Override
    public boolean getOnlineMode() {
        return config.bool("online-mode", true);
    }

    @Override
    public int getPort() {
        return config.integer("server-port", 25565);
    }

    @Override
    public String getIp() {
        return config.string("server-ip", "");
    }

    @Override
    public int getViewDistance() {
        return config.integer("view-distance", 10);
    }

    @Override
    public int getSimulationDistance() {
        return config.integer("simulation-distance", 10);
    }

    @Override
    public String getWorldType() {
        return config.string("level-type", "minecraft:normal");
    }

    @Override
    public boolean getGenerateStructures() {
        return config.bool("generate-structures", true);
    }

    @Override
    public int getMaxWorldSize() {
        return config.integer("max-world-size", 29_999_984);
    }

    @Override
    public boolean getAllowEnd() {
        return true;
    }

    @Override
    public boolean getAllowNether() {
        return config.bool("allow-nether", true);
    }

    @Override
    public boolean getAllowFlight() {
        return config.bool("allow-flight", false);
    }

    @Override
    public boolean isHardcore() {
        return config.bool("hardcore", false);
    }

    @Override
    public boolean isEnforcingSecureProfiles() {
        return config.bool("enforce-secure-profile", true);
    }

    @Override
    public boolean isAcceptingTransfers() {
        return config.bool("accepts-transfers", false);
    }

    @Override
    public boolean getHideOnlinePlayers() {
        return config.bool("hide-online-players", false);
    }

    @Override
    public boolean isLoggingIPs() {
        return config.bool("log-ips", true);
    }

    @Override
    public int getMaxChainedNeighborUpdates() {
        return config.integer("max-chained-neighbor-updates", 1_000_000);
    }

    @Override
    public String getResourcePack() {
        return config.string("resource-pack", "");
    }

    @Override
    public String getResourcePackHash() {
        return config.string("resource-pack-sha1", "");
    }

    @Override
    public String getResourcePackPrompt() {
        return config.string("resource-pack-prompt", "");
    }

    @Override
    public boolean isResourcePackRequired() {
        return config.bool("require-resource-pack", false);
    }

    @Override
    public org.bukkit.ServerLinks getServerLinks() {
        return MagnetiteServerLinks.live(config.string("bug-report-link", ""));
    }

    @Override
    public long getConnectionThrottle() {
        return 4000;
    }

    @Override
    public int getSpawnRadius() {
        return spawnRadius;
    }

    @Override
    public void setSpawnRadius(int value) {
        spawnRadius = value;
    }

    @Override
    public GameMode getDefaultGameMode() {
        return defaultGameMode;
    }

    @Override
    public void setDefaultGameMode(GameMode mode) {
        defaultGameMode = Objects.requireNonNull(mode, "mode");
    }

    @Override
    public boolean forcesDefaultGameMode() {
        return config.bool("force-gamemode", false);
    }

    @Override
    public int getIdleTimeout() {
        return idleTimeout;
    }

    @Override
    public void setIdleTimeout(int threshold) {
        idleTimeout = threshold;
    }

    @Override
    public int getPauseWhenEmptyTime() {
        return pauseWhenEmpty;
    }

    @Override
    public void setPauseWhenEmptyTime(int seconds) {
        pauseWhenEmpty = seconds;
    }

    @Override
    public boolean isPaused() {
        return false;
    }

    @Override
    public void allowPausing(Plugin plugin, boolean value) {
        // Rust owns pausing.
    }

    @Override
    public boolean isTickingWorlds() {
        return false;
    }

    @Override
    public String getMotd() {
        return Text.toLegacy(motd);
    }

    @Override
    public void setMotd(String motd) {
        this.motd = Text.fromLegacy(motd);
    }

    @Override
    public Component motd() {
        return motd;
    }

    @Override
    public void motd(Component motd) {
        this.motd = Objects.requireNonNull(motd, "motd");
    }

    @Override
    public String getShutdownMessage() {
        return Text.toLegacy(shutdownMessage());
    }

    @Override
    public Component shutdownMessage() {
        return Component.text("Server closed");
    }

    @Override
    public String getPermissionMessage() {
        return Text.toLegacy(permissionMessage());
    }

    @Override
    public Component permissionMessage() {
        return Component.text("You do not have permission to use this command.", NamedTextColor.RED);
    }

    @Override
    public Path getLevelDirectory() {
        return worldContainer.toPath().resolve(System.getProperty("magnetite.level-name", MagnetiteWorld.NAME));
    }

    @Override
    public List<String> getInitialEnabledPacks() {
        return List.of("vanilla");
    }

    @Override
    public List<String> getInitialDisabledPacks() {
        return List.of();
    }

    @Override
    public boolean suggestPlayerNamesWhenNullTabCompletions() {
        return true;
    }

    @Override
    public Spigot spigot() {
        return spigot;
    }

    @Override
    public UnsafeValues getUnsafe() {
        return CraftMagicNumbers.INSTANCE;
    }

    @Override
    public <T extends Keyed> Tag<T> getTag(String registry, NamespacedKey tag, Class<T> clazz) {
        Tag<T> known = MaterialTag.find(registry, tag, clazz);
        return known != null ? known : new EmptyTag<>(tag);
    }

    @Override
    public <T extends Keyed> Iterable<Tag<T>> getTags(String registry, Class<T> clazz) {
        return MaterialTag.all(registry, clazz);
    }

    @Override
    public ItemFactory getItemFactory() {
        return MagnetiteItemFactory.INSTANCE;
    }

    @Override
    public <T extends Keyed> @Nullable Registry<T> getRegistry(Class<T> type) {
        return RegistryAccess.registryAccess().getRegistry(type);
    }

    // Tick statistics

    @Override
    public double[] getTPS() {
        return tickStats.tps();
    }

    @Override
    public long[] getTickTimes() {
        return tickStats.tickTimes();
    }

    @Override
    public double getAverageTickTime() {
        return tickStats.averageMillis();
    }

    // Accounts

    @Override
    public OfflinePlayer getOfflinePlayer(String name) {
        if (name.isBlank()) {
            throw new IllegalArgumentException("name cannot be empty");
        }
        Player online = getPlayerExact(name);
        if (online != null) {
            return online;
        }
        // Like Paper only proxy online mode asks the name cache, which may block on a lookup.
        if (getServerConfig().isProxyOnlineMode()) {
            dev.magnetite.bridge.entity.NameCache.Account found = accounts.resolve(name);
            if (found != null) {
                return accounts.get(found.id(), found.name());
            }
        }
        // A name without an account gets the offline mode UUID.
        return accounts.get(offlineUuid(name), name);
    }

    @Override
    public OfflinePlayer getOfflinePlayer(UUID id) {
        Player online = getPlayer(id);
        return online != null ? online : accounts.get(id, null);
    }

    @Override
    public @Nullable OfflinePlayer getOfflinePlayerIfCached(String name) {
        if (name.isEmpty()) {
            throw new IllegalArgumentException("Name cannot be empty");
        }
        Player online = getPlayerExact(name);
        if (online != null) {
            return online;
        }
        // The name cache only, never a lookup, like Paper.
        UUID known = accounts.uuidOf(name);
        return known == null ? null : accounts.get(known, null);
    }

    @Override
    public OfflinePlayer[] getOfflinePlayers() {
        return accounts.all().toArray(new OfflinePlayer[0]);
    }

    @Override
    public Set<OfflinePlayer> getOperators() {
        Set<OfflinePlayer> out = new LinkedHashSet<>();
        for (UUID id : accounts.operators()) {
            out.add(getOfflinePlayer(id));
        }
        return out;
    }

    @Override
    public Set<OfflinePlayer> getWhitelistedPlayers() {
        Set<OfflinePlayer> out = new LinkedHashSet<>();
        for (UUID id : accounts.whitelisted()) {
            out.add(getOfflinePlayer(id));
        }
        return out;
    }

    @Override
    public boolean hasWhitelist() {
        return whitelist;
    }

    @Override
    public void setWhitelist(boolean value) {
        whitelist = value;
    }

    @Override
    public boolean isWhitelistEnforced() {
        return whitelistEnforced;
    }

    @Override
    public void setWhitelistEnforced(boolean value) {
        whitelistEnforced = value;
    }

    @Override
    public void reloadWhitelist() {
        // Rust owns whitelist.json.
    }

    @Override
    public Set<OfflinePlayer> getBannedPlayers() {
        Set<OfflinePlayer> out = new LinkedHashSet<>();
        for (UUID id : accounts.banned()) {
            out.add(getOfflinePlayer(id));
        }
        return out;
    }

    @Override
    public Set<String> getIPBans() {
        return accounts.bannedAddresses();
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T extends BanList<?>> T getBanList(BanList.Type type) {
        return (T) (type == BanList.Type.IP ? accounts.addressBans() : accounts.profileBans());
    }

    @Override
    @SuppressWarnings("unchecked")
    public <B extends BanList<E>, E> B getBanList(BanListType<B> type) {
        return (B) (type == BanListType.IP ? accounts.addressBans() : accounts.profileBans());
    }

    @Override
    public void banIP(String address) {
        accounts.addressBans().addBan(address, null, (java.util.Date) null, null);
    }

    @Override
    public void banIP(InetAddress address) {
        accounts.addressBans().addBan(address, null, (java.util.Date) null, null);
    }

    @Override
    public void unbanIP(String address) {
        accounts.addressBans().pardon(address);
    }

    @Override
    public void unbanIP(InetAddress address) {
        accounts.addressBans().pardon(address);
    }

    @Override
    public PlayerProfile createProfile(UUID uuid) {
        return MagnetitePlayerProfile.of(uuid, null);
    }

    @Override
    public PlayerProfile createProfile(String name) {
        return MagnetitePlayerProfile.of(null, name);
    }

    @Override
    public PlayerProfile createProfile(@Nullable UUID uuid, @Nullable String name) {
        return MagnetitePlayerProfile.of(uuid, name);
    }

    @Override
    public PlayerProfile createProfileExact(@Nullable UUID uuid, @Nullable String name) {
        return MagnetitePlayerProfile.of(uuid, name);
    }

    @Override
    public org.bukkit.profile.PlayerProfile createPlayerProfile(@Nullable UUID uniqueId, @Nullable String name) {
        return MagnetitePlayerProfile.of(uniqueId, name);
    }

    @Override
    public org.bukkit.profile.PlayerProfile createPlayerProfile(UUID uniqueId) {
        return MagnetitePlayerProfile.of(uniqueId, null);
    }

    @Override
    public org.bukkit.profile.PlayerProfile createPlayerProfile(String name) {
        return MagnetitePlayerProfile.of(null, name);
    }

    @Override
    public @Nullable Entity getEntity(UUID uuid) {
        return players.get(uuid);
    }

    @Override
    public void savePlayers() {
        // Rust saves player data.
    }

    // Lifecycle requests that Rust owns

    /** Reloads plugins like Paper, refused when a bootstrapper registered a COMMANDS handler. */
    @Override
    public void reload() {
        if (blocksPluginReloading()) {
            throw new IllegalStateException(org.bukkit.command.defaults.ReloadCommand.RELOADING_DISABLED_MESSAGE);
        }
        reloadCount++;
        loadCommandsConfig();
        Plugin[] old = pluginManager.getPlugins().clone();
        pluginManager.clearPlugins();
        commands.clear();
        commandMap.clearCommands();
        for (Plugin plugin : old) {
            playerMetadata.removeAll(plugin);
        }
        BuiltInCommands.registerBeforePlugins(this);
        int polls = 0;
        while (polls < 50 && !scheduler.getActiveWorkers().isEmpty()) {
            try {
                Thread.sleep(50);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                break;
            }
            polls++;
        }
        for (org.bukkit.scheduler.BukkitWorker worker : scheduler.getActiveWorkers()) {
            Plugin plugin = worker.getOwner();
            logger.severe(String.format("Nag author(s): '%s' of '%s' about the following: %s",
                    plugin.getPluginMeta().getAuthors(), plugin.getPluginMeta().getDisplayName(),
                    "This plugin is not properly shutting down its async tasks when it is being reloaded.  "
                            + "This may cause conflicts with the newly loaded version of the plugin"));
        }
        // Bootstrappers run again with the plugins, so their old handlers go first.
        dev.magnetite.bridge.lifecycle.Lifecycle.unregisterAll(io.papermc.paper.plugin.bootstrap.BootstrapContext.class);
        pluginManager.loadPluginSet(pluginsFolder, adaptersFolder);
        pluginManager.callOnLoad();
        helpMap.clear();
        helpMap.initializeGeneralTopics();
        pluginManager.enablePlugins(PluginLoadOrder.STARTUP);
        pluginManager.enablePlugins(PluginLoadOrder.POSTWORLD);
        commands.fire(org.bukkit.plugin.Plugin.class,
                io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent.Cause.RELOAD);
        BuiltInCommands.registerAfterPlugins(this);
        for (MagnetitePlayer player : players.online()) {
            player.updateCommands();
        }
        pluginManager.callEvent(new ServerLoadEvent(ServerLoadEvent.LoadType.RELOAD));
        pluginManager.updateEventFlags();
    }

    /** Returns how often plugins were reloaded. */
    public int reloadCount() {
        return reloadCount;
    }

    @Override
    public void reloadData() {
        // Like Paper reloadData, the data packs reload as the vanilla reload command does.
        if (!dispatchVanilla(getConsoleSender(), "reload")) {
            logger.warning("Data packs cannot reload without the Rust host");
        }
    }

    @Override
    public void reloadPermissions() {
        pluginManager.clearPermissions();
        for (Plugin plugin : pluginManager.getPlugins()) {
            for (Permission perm : plugin.getDescription().getPermissions()) {
                try {
                    pluginManager.addPermission(perm);
                } catch (IllegalArgumentException e) {
                    logger.log(Level.WARNING, "Plugin " + plugin.getDescription().getFullName()
                            + " tried to register permission '" + perm.getName() + "' but it's already registered", e);
                }
            }
        }
        loadCustomPermissions();
        org.bukkit.util.permissions.DefaultPermissions.registerCorePermissions();
        dev.magnetite.bridge.command.VanillaCommands.registerPermissions();
    }

    @Override
    public boolean reloadCommandAliases() {
        File file = new File(worldContainer, "commands.yml");
        if (!file.isFile()) {
            return false;
        }
        for (String alias : getCommandAliases().keySet()) {
            commandMap.getKnownCommands().remove(alias.toLowerCase(java.util.Locale.ROOT));
        }
        try {
            org.bukkit.configuration.file.YamlConfiguration loaded = new org.bukkit.configuration.file.YamlConfiguration();
            loaded.load(file);
            commandsConfig = loaded;
        } catch (java.io.IOException | org.bukkit.configuration.InvalidConfigurationException e) {
            logger.log(Level.SEVERE, "Cannot load " + file, e);
            return false;
        }
        commandMap.registerServerAliases();
        return true;
    }

    @Override
    public void shutdown() {
        if (!Native.requestShutdown(Text.toJson(shutdownMessage()))) {
            logger.warning("A plugin asked for a shutdown, a version 1 table cannot stop the server so it keeps running");
        }
    }

    @Override
    public void restart() {
        BuiltInCommands.RestartCommand.restart(this);
    }

    // Commands

    @Override
    public SimpleCommandMap getCommandMap() {
        return commandMap;
    }

    @Override
    public @Nullable PluginCommand getPluginCommand(String name) {
        Command command = commandMap.getCommand(name);
        return command instanceof PluginCommand pluginCommand ? pluginCommand : null;
    }

    // Recipes and advancements, through the recipe and player data host calls

    @Override
    public boolean addRecipe(org.bukkit.inventory.@Nullable Recipe recipe) {
        return ServerRecipes.add(recipe);
    }

    @Override
    public boolean addRecipes(Iterable<org.bukkit.inventory.Recipe> recipes) {
        boolean all = true;
        for (org.bukkit.inventory.Recipe r : recipes) {
            all &= ServerRecipes.add(r);
        }
        return all;
    }

    @Override
    public boolean removeRecipe(org.bukkit.NamespacedKey key) {
        return ServerRecipes.remove(key);
    }

    @Override
    public boolean removeRecipes(Iterable<org.bukkit.NamespacedKey> keys) {
        boolean any = false;
        for (org.bukkit.NamespacedKey k : keys) {
            any |= ServerRecipes.remove(k);
        }
        return any;
    }

    private final MagnetitePotionBrewer potionBrewer = new MagnetitePotionBrewer();
    private final MagnetiteDatapackManager datapackManager = new MagnetiteDatapackManager();

    @Override
    @SuppressWarnings({"deprecation", "removal"})
    public org.bukkit.potion.PotionBrewer getPotionBrewer() {
        return potionBrewer;
    }

    @Override
    public io.papermc.paper.datapack.DatapackManager getDatapackManager() {
        return datapackManager;
    }

    @Override
    public com.destroystokyo.paper.entity.ai.MobGoals getMobGoals() {
        return MagnetiteMobGoals.INSTANCE;
    }

    @Override
    public org.bukkit.structure.StructureManager getStructureManager() {
        return dev.magnetite.bridge.world.MagnetiteStructureManager.INSTANCE;
    }

    @Override
    public org.bukkit.entity.EntityFactory getEntityFactory() {
        return dev.magnetite.bridge.entity.MagnetiteEntityFactory.INSTANCE;
    }

    @Override
    public org.bukkit.inventory.@Nullable Recipe getRecipe(org.bukkit.NamespacedKey key) {
        return ServerRecipes.get(key);
    }

    // Crafting a matrix outside a menu, like CraftServer getCraftingRecipe and craftItemResult.

    private static org.bukkit.inventory.ItemStack[] grid(org.bukkit.inventory.ItemStack[] matrix) {
        if (matrix.length > 9) {
            throw new IllegalArgumentException("Crafting matrix must not have more than 9 items");
        }
        int size = matrix.length <= 4 ? 4 : 9;
        org.bukkit.inventory.ItemStack[] out = new org.bukkit.inventory.ItemStack[size];
        System.arraycopy(matrix, 0, out, 0, matrix.length);
        return out;
    }

    @Override
    public org.bukkit.inventory.@Nullable Recipe getCraftingRecipe(org.bukkit.inventory.ItemStack[] craftingMatrix,
            World world) {
        dev.magnetite.bridge.inventory.ItemOps.Crafted crafted = dev.magnetite.bridge.inventory.ItemOps.craft(
                grid(craftingMatrix));
        if (crafted == null) {
            return null;
        }
        org.bukkit.NamespacedKey key = org.bukkit.NamespacedKey.fromString(crafted.recipe());
        return key == null ? null : getRecipe(key);
    }

    @Override
    public org.bukkit.inventory.ItemCraftResult craftItemResult(org.bukkit.inventory.ItemStack[] craftingMatrix,
            World world) {
        return craftResult(craftingMatrix);
    }

    @Override
    public org.bukkit.inventory.ItemCraftResult craftItemResult(org.bukkit.inventory.ItemStack[] craftingMatrix,
            World world, Player player) {
        return craftResult(craftingMatrix);
    }

    private org.bukkit.inventory.ItemCraftResult craftResult(org.bukkit.inventory.ItemStack[] craftingMatrix) {
        org.bukkit.inventory.ItemStack[] cells = grid(craftingMatrix);
        dev.magnetite.bridge.inventory.ItemOps.Crafted crafted = dev.magnetite.bridge.inventory.ItemOps.craft(cells);
        org.bukkit.inventory.ItemStack[] matrix = new org.bukkit.inventory.ItemStack[craftingMatrix.length];
        List<org.bukkit.inventory.ItemStack> overflow = new ArrayList<>();
        if (crafted == null) {
            for (int i = 0; i < matrix.length; i++) {
                matrix[i] = craftingMatrix[i] == null ? org.bukkit.inventory.ItemStack.empty() : craftingMatrix[i].clone();
            }
            return new CraftResult(org.bukkit.inventory.ItemStack.empty(), matrix, overflow);
        }
        // Like ResultSlot, each cell loses one item and its remainder takes the spot or overflows.
        for (int i = 0; i < matrix.length; i++) {
            org.bukkit.inventory.ItemStack in = craftingMatrix[i] == null ? org.bukkit.inventory.ItemStack.empty()
                    : craftingMatrix[i].clone();
            if (!in.isEmpty()) {
                in.setAmount(in.getAmount() - 1);
                if (in.getAmount() <= 0) {
                    in = org.bukkit.inventory.ItemStack.empty();
                }
            }
            org.bukkit.inventory.ItemStack rest = i < crafted.remaining().size() ? crafted.remaining().get(i)
                    : org.bukkit.inventory.ItemStack.empty();
            if (!rest.isEmpty()) {
                if (in.isEmpty()) {
                    in = rest;
                } else if (in.isSimilar(rest)) {
                    in.setAmount(in.getAmount() + rest.getAmount());
                } else {
                    overflow.add(rest);
                }
            }
            matrix[i] = in;
        }
        return new CraftResult(crafted.result(), matrix, overflow);
    }

    private record CraftResult(org.bukkit.inventory.ItemStack result, org.bukkit.inventory.ItemStack[] matrix,
            List<org.bukkit.inventory.ItemStack> overflow) implements org.bukkit.inventory.ItemCraftResult {

        @Override
        public org.bukkit.inventory.ItemStack getResult() {
            return result;
        }

        @Override
        public org.bukkit.inventory.ItemStack[] getResultingMatrix() {
            return matrix.clone();
        }

        @Override
        public List<org.bukkit.inventory.ItemStack> getOverflowItems() {
            return overflow;
        }
    }

    // Merchants, the tick manager, the icon and the resource pack

    @Override
    public org.bukkit.inventory.Merchant createMerchant() {
        return new dev.magnetite.bridge.entity.PluginMerchant(Component.translatable("entity.minecraft.villager"));
    }

    @Override
    public org.bukkit.inventory.Merchant createMerchant(@Nullable Component title) {
        return new dev.magnetite.bridge.entity.PluginMerchant(
                title == null ? Component.translatable("entity.minecraft.villager") : title);
    }

    @Override
    public org.bukkit.inventory.Merchant createMerchant(@Nullable String title) {
        return createMerchant(title == null ? null : Text.fromLegacy(title));
    }

    private final MagnetiteTickManager tickManager = new MagnetiteTickManager();

    @Override
    public org.bukkit.ServerTickManager getServerTickManager() {
        return tickManager;
    }

    @Override
    public org.bukkit.map.MapView createMap(World world) {
        org.bukkit.map.MapView view = dev.magnetite.bridge.map.MagnetiteMapView.create(world);
        if (view == null) {
            throw new IllegalStateException("Maps cannot be created before the world runs");
        }
        return view;
    }

    // Like CraftServer createExplorerMap, a filled map at zoom two pointing at the nearest structure.
    private org.bukkit.inventory.ItemStack explorer(Location location, boolean byType, String key,
            org.bukkit.map.MapCursor.Type icon, int radius) {
        dev.magnetite.bridge.Wire.Writer w = new dev.magnetite.bridge.Wire.Writer().i32(9)
                .i32(location.getBlockX()).i32(location.getBlockZ()).i32(byType ? 1 : 0).text(key)
                .text(icon.getKey().toString()).i32(radius);
        dev.magnetite.bridge.HostCall.Result r = dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.SERVER,
                0, w.toBytes());
        org.bukkit.inventory.ItemStack map = r.ok()
                ? dev.magnetite.bridge.inventory.ItemCodec.decode(r.reader().bytes()) : null;
        if (map == null || map.isEmpty()) {
            throw new IllegalStateException("No structure " + key + " near " + location);
        }
        return map;
    }

    @Override
    public org.bukkit.inventory.ItemStack createExplorerMap(World world, Location location,
            org.bukkit.StructureType structureType, int radius, boolean findUnexplored) {
        // The old structure types name a structure or a structure tag of the same key.
        return explorer(location, false, structureType.getKey().toString(), structureType.getMapIcon(), radius);
    }

    @Override
    public org.bukkit.inventory.ItemStack createExplorerMap(World world, Location location,
            org.bukkit.generator.structure.StructureType structureType, org.bukkit.map.MapCursor.Type mapIcon,
            int radius, boolean findUnexplored) {
        return explorer(location, true, structureType.getKey().toString(), mapIcon, radius);
    }

    @Override
    public org.bukkit.inventory.ItemStack createExplorerMap(World world, Location location,
            org.bukkit.generator.structure.Structure structure, org.bukkit.map.MapCursor.Type mapIcon, int radius,
            boolean findUnexplored) {
        return explorer(location, false, structure.getKey().toString(), mapIcon, radius);
    }

    @Override
    public org.bukkit.map.@Nullable MapView getMap(int id) {
        return dev.magnetite.bridge.map.MagnetiteMapView.get(id);
    }

    @Override
    public io.papermc.paper.configuration.ServerConfiguration getServerConfig() {
        // The proxy table of magnetite.toml stands for the Paper proxies settings.
        String proxy = System.getProperty("magnetite.proxy", "none");
        boolean enabled = !proxy.equals("none");
        boolean online = getOnlineMode();
        return new io.papermc.paper.configuration.ServerConfiguration() {
            @Override
            public boolean isProxyOnlineMode() {
                return online || enabled;
            }

            @Override
            public boolean isProxyEnabled() {
                return enabled;
            }
        };
    }

    @Override
    public void updateResources() {
        dev.magnetite.bridge.HostCall.call(dev.magnetite.bridge.HostCall.SERVER, 0,
                new dev.magnetite.bridge.Wire.Writer().i32(2).toBytes());
    }

    private volatile @Nullable MagnetiteServerIcon icon;
    private volatile boolean iconRead;

    @Override
    public org.bukkit.util.@Nullable CachedServerIcon getServerIcon() {
        if (!iconRead) {
            File file = new File(worldContainer, "server-icon.png");
            if (file.isFile()) {
                try {
                    icon = MagnetiteServerIcon.load(file);
                } catch (Exception e) {
                    logger.log(Level.WARNING, "Couldn't load server icon", e);
                }
            }
            iconRead = true;
        }
        return icon;
    }

    @Override
    public org.bukkit.util.CachedServerIcon loadServerIcon(File file) throws Exception {
        return MagnetiteServerIcon.load(file);
    }

    @Override
    public org.bukkit.util.CachedServerIcon loadServerIcon(java.awt.image.BufferedImage image) throws Exception {
        return MagnetiteServerIcon.of(image);
    }

    @Override
    public org.bukkit.packs.@Nullable ResourcePack getServerResourcePack() {
        String url = getResourcePack();
        if (url.isEmpty()) {
            return null;
        }
        // Like the dedicated server properties, a missing id comes from the url.
        String configured = config.string("resource-pack-id", "");
        UUID id;
        try {
            id = configured.isEmpty() ? UUID.nameUUIDFromBytes(url.getBytes(StandardCharsets.UTF_8))
                    : UUID.fromString(configured);
        } catch (IllegalArgumentException e) {
            id = UUID.nameUUIDFromBytes(url.getBytes(StandardCharsets.UTF_8));
        }
        String hash = getResourcePackHash();
        String prompt = getResourcePackPrompt();
        boolean required = isResourcePackRequired();
        UUID packId = id;
        return new org.bukkit.packs.ResourcePack() {
            @Override
            public UUID getId() {
                return packId;
            }

            @Override
            public String getUrl() {
                return url;
            }

            @Override
            public @Nullable String getHash() {
                return hash.isEmpty() ? null : hash;
            }

            @Override
            public @Nullable String getPrompt() {
                return prompt.isEmpty() ? null : prompt;
            }

            @Override
            public boolean isRequired() {
                return required;
            }
        };
    }

    @Override
    public boolean hasRecipe(org.bukkit.NamespacedKey key) {
        return ServerRecipes.get(key) != null;
    }

    @Override
    public java.util.Iterator<org.bukkit.inventory.Recipe> recipeIterator() {
        return ServerRecipes.iterator();
    }

    @Override
    @SuppressWarnings("deprecation")
    public List<org.bukkit.inventory.Recipe> getRecipesFor(org.bukkit.inventory.ItemStack result) {
        List<org.bukkit.inventory.Recipe> out = new ArrayList<>();
        for (org.bukkit.inventory.Recipe r : ServerRecipes.all()) {
            org.bukkit.inventory.ItemStack made = r.getResult();
            if (made.getType() == result.getType()
                    && (result.getDurability() == -1 || made.getDurability() == result.getDurability())) {
                out.add(r);
            }
        }
        return out;
    }

    @Override
    public void clearRecipes() {
        ServerRecipes.clear();
    }

    @Override
    public void resetRecipes() {
        ServerRecipes.reset();
    }

    @Override
    public void updateRecipes() {
        // Rust sends the recipe list again after every change, so there is nothing left to send.
    }

    @Override
    public org.bukkit.advancement.@Nullable Advancement getAdvancement(org.bukkit.NamespacedKey key) {
        return MagnetiteAdvancement.get(key);
    }

    @Override
    public java.util.Iterator<org.bukkit.advancement.Advancement> advancementIterator() {
        return java.util.Collections.unmodifiableList(MagnetiteAdvancement.list()).iterator();
    }

    @Override
    public boolean dispatchCommand(CommandSender sender, String commandLine) {
        if (!isPrimaryThread()) {
            throw new IllegalStateException("Command dispatched off the Server thread " + commandLine);
        }
        try {
            String line = commandLine.startsWith("/") ? commandLine.substring(1) : commandLine;
            int space = line.indexOf(' ');
            String label = (space < 0 ? line : line.substring(0, space)).toLowerCase(java.util.Locale.ROOT);
            // Brigadier commands get the raw line, so spacing and case reach the dispatcher intact.
            if (commandMap.getCommand(label) instanceof dev.magnetite.bridge.command.BrigadierCommand brigadier) {
                String literal = brigadier.getName();
                brigadier.run(sender, space < 0 ? literal : literal + line.substring(space));
                return true;
            }
            if (commandMap.dispatch(sender, commandLine)) {
                return true;
            }
            return dispatchVanilla(sender, line);
        } catch (CommandException e) {
            logger.log(Level.SEVERE, "Command exception for " + sender.getName() + " running " + commandLine, e);
            sender.sendMessage(Component.text("An internal error occurred while attempting to perform this command",
                    NamedTextColor.RED));
            return true;
        }
    }
}
