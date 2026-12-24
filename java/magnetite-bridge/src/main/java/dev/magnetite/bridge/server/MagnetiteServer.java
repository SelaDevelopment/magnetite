package dev.magnetite.bridge.server;

import com.destroystokyo.paper.entity.ai.MobGoals;
import com.destroystokyo.paper.event.server.WhitelistToggleEvent;
import com.destroystokyo.paper.profile.PlayerProfile;
import com.google.common.base.Preconditions;
import com.mojang.brigadier.StringReader;
import com.mojang.brigadier.exceptions.CommandSyntaxException;
import dev.magnetite.api.MagnetiteHost;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.EventFlags;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Native;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.api.Packets;
import dev.magnetite.bridge.api.PluginCosts;
import dev.magnetite.bridge.api.ServerApi;
import dev.magnetite.bridge.api.TileTasks;
import dev.magnetite.bridge.base.AbstractServer;
import dev.magnetite.bridge.bootstrap.BootstrapEvents;
import dev.magnetite.bridge.command.CommandTable;
import dev.magnetite.bridge.command.MagnetiteCommands;
import dev.magnetite.bridge.command.Selector;
import dev.magnetite.bridge.command.SourceStack;
import dev.magnetite.bridge.command.VanillaCommand;
import dev.magnetite.bridge.command.VanillaCommands;
import dev.magnetite.bridge.entity.Authlib;
import dev.magnetite.bridge.entity.EntityApis;
import dev.magnetite.bridge.entity.MagnetiteEntityFactory;
import dev.magnetite.bridge.entity.MagnetiteMob;
import dev.magnetite.bridge.entity.MagnetitePlayer;
import dev.magnetite.bridge.entity.MagnetitePlayerProfile;
import dev.magnetite.bridge.entity.NameCache;
import dev.magnetite.bridge.entity.OfflinePlayerStore;
import dev.magnetite.bridge.entity.PlayerMetadataStore;
import dev.magnetite.bridge.entity.PlayerRegistry;
import dev.magnetite.bridge.entity.PluginMerchant;
import dev.magnetite.bridge.generator.CreatorInfo;
import dev.magnetite.bridge.generator.GeneratorHost;
import dev.magnetite.bridge.generator.LegacyChunkData;
import dev.magnetite.bridge.generator.WorldGeneration;
import dev.magnetite.bridge.inventory.ItemCodec;
import dev.magnetite.bridge.inventory.ItemOps;
import dev.magnetite.bridge.inventory.MagnetiteInventory;
import dev.magnetite.bridge.inventory.MagnetiteItemFactory;
import dev.magnetite.bridge.inventory.MetaViews;
import dev.magnetite.bridge.inventory.TileInventories;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.logging.NativeLogHandler;
import dev.magnetite.bridge.map.MagnetiteMapView;
import dev.magnetite.bridge.map.MapColors;
import dev.magnetite.bridge.net.PlayerChannels;
import dev.magnetite.bridge.plugin.MagnetitePluginManager;
import dev.magnetite.bridge.plugin.PluginHost;
import dev.magnetite.bridge.registry.MaterialTag;
import dev.magnetite.bridge.scheduler.AsyncPool;
import dev.magnetite.bridge.scheduler.MagnetiteAsyncScheduler;
import dev.magnetite.bridge.scheduler.MagnetiteGlobalScheduler;
import dev.magnetite.bridge.scheduler.MagnetiteRegionScheduler;
import dev.magnetite.bridge.scheduler.MagnetiteScheduler;
import dev.magnetite.bridge.scheduler.ScheduledTaskQueue;
import dev.magnetite.bridge.scoreboard.MagnetiteScoreboardManager;
import dev.magnetite.bridge.vanilla.LiveTick;
import dev.magnetite.bridge.world.KeyLootTable;
import dev.magnetite.bridge.world.MagnetiteStructureManager;
import dev.magnetite.bridge.world.MagnetiteWorld;
import dev.magnetite.bridge.world.MagnetiteWorldBorder;
import dev.magnetite.bridge.world.StateBlockData;
import dev.magnetite.bridge.world.WorldRecord;
import io.papermc.paper.ban.BanListType;
import io.papermc.paper.configuration.ServerConfiguration;
import io.papermc.paper.datapack.DatapackManager;
import io.papermc.paper.math.Position;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.lifecycle.event.registrar.ReloadableRegistrarEvent;
import io.papermc.paper.plugin.lifecycle.event.types.LifecycleEvents;
import io.papermc.paper.registry.RegistryAccess;
import io.papermc.paper.threadedregions.RegionizedServerInitEvent;
import io.papermc.paper.threadedregions.scheduler.AsyncScheduler;
import io.papermc.paper.threadedregions.scheduler.GlobalRegionScheduler;
import io.papermc.paper.threadedregions.scheduler.RegionScheduler;
import java.awt.image.BufferedImage;
import java.io.File;
import java.io.IOException;
import java.io.Reader;
import java.net.InetAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.Date;
import java.util.HashSet;
import java.util.Iterator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Queue;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.Callable;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.ConcurrentSkipListMap;
import java.util.function.Consumer;
import java.util.logging.Level;
import java.util.logging.Logger;
import java.util.regex.Pattern;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.key.Key;
import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.md_5.bungee.api.chat.BaseComponent;
import org.bukkit.BanList;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Keyed;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.NamespacedKey;
import org.bukkit.OfflinePlayer;
import org.bukkit.Registry;
import org.bukkit.ServerLinks;
import org.bukkit.ServerTickManager;
import org.bukkit.StructureType;
import org.bukkit.Tag;
import org.bukkit.UnsafeValues;
import org.bukkit.Warning;
import org.bukkit.World;
import org.bukkit.WorldBorder;
import org.bukkit.WorldCreator;
import org.bukkit.advancement.Advancement;
import org.bukkit.block.data.BlockData;
import org.bukkit.boss.BarColor;
import org.bukkit.boss.BarFlag;
import org.bukkit.boss.BarStyle;
import org.bukkit.boss.BossBar;
import org.bukkit.boss.KeyedBossBar;
import org.bukkit.command.Command;
import org.bukkit.command.CommandException;
import org.bukkit.command.CommandSender;
import org.bukkit.command.ConsoleCommandSender;
import org.bukkit.command.PluginCommand;
import org.bukkit.command.PluginIdentifiableCommand;
import org.bukkit.command.RemoteConsoleCommandSender;
import org.bukkit.command.SimpleCommandMap;
import org.bukkit.command.defaults.ReloadCommand;
import org.bukkit.configuration.InvalidConfigurationException;
import org.bukkit.configuration.file.YamlConfiguration;
import org.bukkit.configuration.serialization.ConfigurationSerialization;
import org.bukkit.craftbukkit.CraftServer;
import org.bukkit.craftbukkit.inventory.SerializableMeta;
import org.bukkit.craftbukkit.scoreboard.CraftCriteria;
import org.bukkit.craftbukkit.util.CraftMagicNumbers;
import org.bukkit.entity.Entity;
import org.bukkit.entity.EntityFactory;
import org.bukkit.entity.Player;
import org.bukkit.entity.SpawnCategory;
import org.bukkit.event.inventory.InventoryType;
import org.bukkit.event.server.BroadcastMessageEvent;
import org.bukkit.event.server.ServerLoadEvent;
import org.bukkit.event.world.WorldInitEvent;
import org.bukkit.event.world.WorldLoadEvent;
import org.bukkit.event.world.WorldUnloadEvent;
import org.bukkit.generator.BiomeProvider;
import org.bukkit.generator.ChunkGenerator;
import org.bukkit.generator.structure.Structure;
import org.bukkit.help.HelpMap;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.InventoryHolder;
import org.bukkit.inventory.ItemCraftResult;
import org.bukkit.inventory.ItemFactory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.Merchant;
import org.bukkit.inventory.Recipe;
import org.bukkit.loot.LootTable;
import org.bukkit.map.MapCursor;
import org.bukkit.map.MapView;
import org.bukkit.packs.ResourcePack;
import org.bukkit.permissions.Permissible;
import org.bukkit.permissions.Permission;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginLoadOrder;
import org.bukkit.plugin.PluginManager;
import org.bukkit.plugin.ServicesManager;
import org.bukkit.plugin.SimplePluginManager;
import org.bukkit.plugin.SimpleServicesManager;
import org.bukkit.plugin.messaging.Messenger;
import org.bukkit.potion.PotionBrewer;
import org.bukkit.scheduler.BukkitScheduler;
import org.bukkit.scheduler.BukkitWorker;
import org.bukkit.scoreboard.Criteria;
import org.bukkit.scoreboard.ScoreboardManager;
import org.bukkit.structure.StructureManager;
import org.bukkit.util.CachedServerIcon;
import org.bukkit.util.StructureSearchResult;
import org.bukkit.util.permissions.DefaultPermissions;
import org.jspecify.annotations.Nullable;
import org.yaml.snakeyaml.Yaml;

/** The Bukkit server. */
@SuppressWarnings({"deprecation", "removal"})
public abstract class MagnetiteServer extends AbstractServer implements PluginHost, MagnetiteHost {

    /** System property naming the plugins folder. */
    public static final String PLUGINS_PROPERTY = "magnetite.plugins";

    /** System property naming the community adapters folder. */
    public static final String ADAPTERS_PROPERTY = "magnetite.adapters";

    /** System property holding the player limit reported to plugins. */
    public static final String MAX_PLAYERS_PROPERTY = "magnetite.max-players";

    private final Logger logger = Logger.getLogger(NativeLogHandler.SERVER_LOGGER);
    private final File pluginsFolder;
    // Community adapter jars that extend other plugins.
    private final @Nullable File adaptersFolder = configuredAdapters();
    // The server folder Rust runs in.
    private final File worldContainer = new File(System.getProperty("magnetite.server-dir", "."));
    private final ServerConfig config;
    private final OfflinePlayerStore accounts;
    private final PlayerMetadataStore playerMetadata = new PlayerMetadataStore();
    private final TickStats tickStats = new TickStats();
    private final Queue<Runnable> internalTasks = new ConcurrentLinkedQueue<>();
    private final EventFlags flags;
    private final MagnetiteWorld world;
    // Every world by Rust id.
    private final ConcurrentSkipListMap<Integer, MagnetiteWorld> worldMap =
            new ConcurrentSkipListMap<>();
    private final PlayerRegistry players;
    private final ServerApi magnetite;
    private final AsyncPool pool = new AsyncPool();
    private final MagnetiteScheduler scheduler;
    private final ScheduledTaskQueue globalQueue;
    private final MagnetiteGlobalScheduler globalScheduler;
    private final MagnetiteRegionScheduler regionScheduler;
    private final MagnetiteAsyncScheduler asyncScheduler;
    private final MagnetitePluginManager pluginManager;
    // What Bukkit hands to plugins. It forwards every call to pluginManager.
    private final SimplePluginManager front;
    private final SimpleServicesManager servicesManager = new SimpleServicesManager();
    private final HostMessenger messenger = new HostMessenger();
    private final SimpleCommandMap commandMap;
    private final MagnetiteCommands commands;
    private final ChatProcessor chat;
    private final Map<NamespacedKey, KeyedBar> keyedBars = new ConcurrentHashMap<>();
    private final MagnetiteConsole console;
    private final Dispatcher dispatcher;
    private final Spigot spigot = new Spigot() {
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
    // The commands.yml settings.
    private volatile YamlConfiguration commandsConfig =
            new YamlConfiguration();
    // The settings call of the host and its field that changes nothing.
    private static final int SETTINGS = 16;
    private static final Pattern SPACES = Pattern.compile("\\s+");
    private static final int NO_SETTING = -1;

    // Asks only whether a world may unload now.
    private static final int ASK_UNLOAD = 2;

    private volatile int reloadCount;
    // Worlds appear only after STARTUP plugins are enabled.
    private volatile boolean worldsLoaded;
    // Worlds plugins make for a short time.
    private final Set<Integer> temporary = ConcurrentHashMap.newKeySet();
    // Temporary worlds that were busy when a plugin closed them.
    private final Set<MagnetiteWorld> closing = ConcurrentHashMap.newKeySet();
    private volatile boolean netherEnabled = true;
    private volatile boolean endEnabled = true;
    private volatile int maxPlayers;
    private volatile boolean stopping;
    private final LiveSettings live;
    private volatile boolean whitelist;
    private volatile boolean whitelistEnforced;

    /** Creates the server. Only the CraftServer subclass calls this. */
    @SuppressWarnings("this-escape")
    protected MagnetiteServer(EventFlags flags, File pluginsFolder) {
        long tick = Native.currentTick();
        this.flags = flags;
        this.pluginsFolder = pluginsFolder;
        this.config = new ServerConfig(worldContainer, logger);
        this.maxPlayers = Integer.getInteger(MAX_PLAYERS_PROPERTY, config.integer("max-players", 20));
        this.live = new LiveSettings(config);
        this.whitelist = config.bool("white-list", false);
        this.whitelistEnforced = config.bool("enforce-whitelist", false);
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
        this.magnetite = new ServerApi(new Packets(players::get), worldMap::get, pool.workers());
        this.scheduler = new MagnetiteScheduler(tick, pool);
        this.globalQueue = new ScheduledTaskQueue(tick);
        this.globalScheduler = new MagnetiteGlobalScheduler(globalQueue);
        this.regionScheduler = new MagnetiteRegionScheduler(globalQueue);
        this.asyncScheduler = new MagnetiteAsyncScheduler(pool);
        this.commandMap = new SimpleCommandMap(this, new CommandTable());
        this.commands = new MagnetiteCommands(commandMap, logger);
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
        MapColors.install();
        Bukkit.setServer(server);
        ConfigurationSerialization.registerClass(MagnetitePlayerProfile.class);
        ConfigurationSerialization.registerClass(SerializableMeta.class);
        MetaViews.register();
        server.loadCommandsConfig();
        // Warns once at start when Mojang authlib is missing.
        Authlib.present();
        // Mojang's classes start before plugins load.
        VanillaMode.start(server.logger, pluginsFolder, server.adaptersFolder);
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
        // Paper and Spigot commands come before plugins.
        BuiltInCommands.registerBeforePlugins(server);
        server.pluginManager.loadPluginSet(pluginsFolder, adapters);
        server.pluginManager.callOnLoad();
        server.helpMap.initializeGeneralTopics();
        server.pluginManager.enablePlugins(PluginLoadOrder.STARTUP);
        server.loadWorlds();
        server.pluginManager.enablePlugins(PluginLoadOrder.POSTWORLD);
        // Plugin owned COMMANDS handlers run once every plugin is enabled.
        server.commands.fire(Plugin.class,
                ReloadableRegistrarEvent.Cause.INITIAL);
        BuiltInCommands.registerAfterPlugins(server);
        server.commands.announce();
        server.pluginManager.callEvent(new RegionizedServerInitEvent());
        ServerHooks.announceSoftware(server);
        server.pluginManager.callEvent(new ServerLoadEvent(ServerLoadEvent.LoadType.STARTUP));
        server.pluginManager.updateEventFlags();
        Plugin[] all = server.pluginManager.getPlugins();
        long adapterCount = Arrays.stream(all).filter(server.pluginManager::isAdapter).count();
        server.logger.info("Magnetite bridge ready with " + (all.length - adapterCount) + " plugins and "
                + adapterCount + " adapters");
        return server;
    }

    // The adapters folder Rust names.
    private static @Nullable File configuredAdapters() {
        String path = System.getProperty(ADAPTERS_PROPERTY, "");
        return path.isEmpty() ? null : new File(path);
    }

    private void loadWorlds() {
        // GameRule must initialize before GameRules.
        try {
            Class.forName("org.bukkit.GameRule", true, World.class.getClassLoader());
        } catch (ClassNotFoundException | LinkageError e) {
            logger.log(Level.WARNING, "Could not initialize GameRule", e);
        }
        worldsLoaded = true;
        if (ownsServerDir()) {
            TemporaryFiles.sweep(getLevelDirectory());
        }
        netherEnabled = worldMap.containsKey(1);
        endEnabled = worldMap.containsKey(2);
        File bukkitYml = new File(worldContainer, "bukkit.yml");
        for (World w : worlds()) {
            // Bukkit.yml may name a plugin generator for the worlds that load at startup.
            WorldGeneration gen = null;
            boolean needsSpawn = false;
            if (HostCall.available() && w instanceof MagnetiteWorld mw) {
                try {
                    gen = GeneratorHost.configured(w, bukkitYml);
                    if (gen != null) {
                        needsSpawn = GeneratorHost.attach(w, mw.rustId(), gen);
                        ChunkGenerator g = gen.generator();
                        if (g != null) {
                            w.getPopulators().addAll(g.getDefaultPopulators(w));
                        }
                    }
                } catch (RuntimeException e) {
                    logger.log(Level.SEVERE, "Could not set the generator of " + w.getName(), e);
                }
            }
            pluginManager.callEvent(new WorldInitEvent(w));
            if (gen != null && needsSpawn && w instanceof MagnetiteWorld mw) {
                try {
                    GeneratorHost.spawn(w, mw.rustId(), gen.generator());
                } catch (RuntimeException e) {
                    logger.log(Level.SEVERE, "Could not set the spawn of " + w.getName(), e);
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

    // The worlds Rust runs.
    private List<World> worlds() {
        List<World> out = new ArrayList<>(worldMap.size());
        for (MagnetiteWorld w : worldMap.values()) {
            if (!temporary.contains(w.rustId())) {
                out.add(w);
            }
        }
        return Collections.unmodifiableList(out);
    }

    /** Returns a world plugins can see by its Rust id. */
    public @Nullable MagnetiteWorld shownWorld(int id) {
        return worldsLoaded && !temporary.contains(id) ? worldMap.get(id) : null;
    }

    /** Returns a world by its Rust id. */
    MagnetiteWorld world(int id) {
        MagnetiteWorld w = worldMap.get(id);
        if (w == null && id > 0) {
            refreshWorlds();
            w = worldMap.get(id);
        }
        return w != null ? w : world;
    }

    // Syncs the world list with Rust.
    private void refreshWorlds() {
        if (!HostCall.available()) {
            return;
        }
        HostCall.Result r = HostCall.call(HostCall.WORLD_LIST, 0, new byte[0]);
        if (!r.ok()) {
            return;
        }
        Set<Integer> seen = new HashSet<>();
        List<MagnetiteWorld> fresh = new ArrayList<>();
        for (WorldRecord rec : WorldRecord.readAll(r.data())) {
            seen.add(rec.id());
            MagnetiteWorld before = worldMap.get(rec.id());
            MagnetiteWorld now = adopt(rec);
            if (now != before) {
                fresh.add(now);
            }
        }
        worldMap.keySet().removeIf(id -> id != 0 && !seen.contains(id));
        // A world Rust made after startup loads like a new Paper level.
        if (worldsLoaded && pluginManager != null && isPrimaryThread()) {
            for (MagnetiteWorld w : fresh) {
                pluginManager.callEvent(new WorldInitEvent(w));
                pluginManager.callEvent(new WorldLoadEvent(w));
            }
        }
    }

    // The world object of a record.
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

    // The server folder. Config files are only written there.
    private static boolean ownsServerDir() {
        return System.getProperty("magnetite.server-dir") != null;
    }

    // Reads commands.yml.
    private void loadCommandsConfig() {
        File file = new File(worldContainer, "commands.yml");
        YamlConfiguration loaded =
                YamlConfiguration.loadConfiguration(file);
        YamlConfiguration defaults = new YamlConfiguration();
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
            } catch (IOException e) {
                logger.log(Level.SEVERE, "Could not save " + file, e);
            }
        }
        commandsConfig = loaded;
    }

    /** Adds the permissions of permissions.yml. */
    @SuppressWarnings("unchecked")
    void loadCustomPermissions() {
        File file = new File(worldContainer, "permissions.yml");
        if (!file.isFile()) {
            if (ownsServerDir()) {
                try {
                    file.createNewFile();
                } catch (IOException e) {
                    logger.log(Level.FINE, "Could not create " + file, e);
                }
            }
            return;
        }
        Map<String, Map<String, Object>> perms;
        try (Reader reader = Files.newBufferedReader(file.toPath(), StandardCharsets.UTF_8)) {
            Object loaded = new Yaml().load(reader);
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

    /** Queues work for the start of the next tick. */
    void queueInternalTask(Runnable task) {
        internalTasks.add(task);
    }

    /** Stops the server. */
    void stopWith(Component message) {
        if (!Native.requestShutdown(Text.toJson(message))) {
            logger.warning("A version 1 table cannot stop the server so it keeps running");
        }
    }

    /** Tells whether a bootstrapper registered a COMMANDS handler. */
    public boolean blocksPluginReloading() {
        return Lifecycle.hasHandlers(
                LifecycleEvents.COMMANDS,
                BootstrapContext.class);
    }

    /** Returns the Brigadier registrar behind LifecycleEvents COMMANDS. */
    public MagnetiteCommands commands() {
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

    /** Returns what plugins make of a chat message. */
    public Component decorateChat(@Nullable Player player, Component message) {
        return chat.decorated(player, message);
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

    /** Returns the plugin manager. */
    public MagnetitePluginManager plugins() {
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

    /** Runs work on the Server thread. */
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
        if (!closing.isEmpty()) {
            closing.removeIf(w -> !isOpen(w) || dropTemporary(w));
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
        if (VanillaMode.ready()) {
            LiveTick.finish();
        }
        saveWorldValues();
        scheduler.cancelAll();
        globalQueue.cancelAll();
        asyncScheduler.cancelAll();
        pool.shutdown(2000);
        chat.shutdown();
        PlayerChannels.stopWaiting();
        flags.clear();
        logger.info("Magnetite bridge stopped");
    }

    /** Saves the data plugins stored on worlds. */
    void saveWorldValues() {
        for (MagnetiteWorld w : worldMap.values()) {
            w.saveValues();
        }
    }

    /** Sends a system message to every player through one broadcast downcall and logs it. */
    void broadcastToAll(Component message) {
        Native.broadcast(Text.toJson(message));
        logger.info(Text.toConsole(message));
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
        TileTasks.cancel(plugin);
        asyncScheduler.cancelTasks(plugin);
        for (MagnetitePlayer player : players.online()) {
            player.entityScheduler().cancel(plugin);
        }
        EntityApis.cancelSchedulers(plugin);
        live.allowPausing(plugin, true);
        servicesManager.unregisterAll(plugin);
        magnetite.packets().release(plugin);
        messenger.unregisterIncomingPluginChannel(plugin);
        messenger.unregisterOutgoingPluginChannel(plugin);
        // The chunk tickets of a plugin go with it.
        if (HostCall.available()) {
            for (World world : getWorlds()) {
                world.removePluginChunkTickets(plugin);
            }
        }
    }

    /** Runs a vanilla command in Rust. Sender minus two is RCON. */
    public boolean dispatchVanilla(CommandSender sender, String line) {
        if (!HostCall.available() || line.isBlank()) {
            return false;
        }
        int id = sender instanceof MagnetitePlayer player ? player.getEntityId()
                : sender instanceof RemoteConsoleCommandSender ? -2 : -1;
        return HostCall.call(HostCall.VANILLA_COMMAND, 0,
                new Wire.Writer().i32(id).text(line).toBytes()).ok();
    }

    @Override
    public void afterBootstrap() {
        BootstrapEvents.afterBootstrap(datapackManager);
        // Bootstrap owned COMMANDS handlers run once the bootstrappers are done.
        commands.fire(BootstrapContext.class,
                ReloadableRegistrarEvent.Cause.INITIAL);
    }

    // Identity

    @Override
    public String getName() {
        return MagnetiteBuildInfo.BRAND;
    }

    @Override
    public ServerApi magnetite() {
        return magnetite;
    }

    @Override
    public String getVersion() {
        return MagnetiteBuildInfo.serverVersion(MinecraftVersion.BUILD) + " (MC: " + MagnetiteBuildInfo.MINECRAFT_VERSION + ")";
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
        // Only proxy online mode asks the name cache.
        if (!getServerConfig().isProxyOnlineMode()) {
            return offlineUuid(playerName);
        }
        NameCache.Account found = accounts.resolve(playerName);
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
        int[] live = setting(NO_SETTING, 0);
        return live == null ? maxPlayers : live[0];
    }

    @Override
    public void setMaxPlayers(int maxPlayers) {
        this.maxPlayers = maxPlayers;
        setting(0, maxPlayers);
    }

    // Writes one setting and reads the player limit and the whitelist flags. Null without a running server.
    private static int @Nullable [] setting(int field, int value) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(SETTINGS).i32(field).i32(value).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        return new int[] {in.i32(), in.i32(), in.i32()};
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
    public BlockData createBlockData(Material material) {
        return StateBlockData.ofMaterial(material);
    }

    @Override
    public BlockData createBlockData(Material material,
            @Nullable Consumer<? super BlockData> consumer) {
        BlockData data = createBlockData(material);
        if (consumer != null) {
            consumer.accept(data);
        }
        return data;
    }

    @Override
    public BlockData createBlockData(String data) {
        return StateBlockData.parse(data);
    }

    @Override
    public BlockData createBlockData(@Nullable Material material, @Nullable String data) {
        if (material == null) {
            return createBlockData(data == null ? "minecraft:air" : data);
        }
        return data == null ? createBlockData(material)
                : StateBlockData.parse(material, data);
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
    public World getRespawnWorld() {
        World chosen = worldMap.get(live.get(LiveSettings.RESPAWN_WORLD));
        return chosen != null ? chosen : world;
    }

    @Override
    public void setRespawnWorld(World world) {
        Preconditions.checkArgument(world != null, "world cannot be null");
        live.set(LiveSettings.RESPAWN_WORLD, ((MagnetiteWorld) world).rustId());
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
    public BossBar createBossBar(@Nullable String title, BarColor color,
            BarStyle style, BarFlag... flags) {
        return new MagnetiteBossBar(title, color, style, flags);
    }

    @Override
    public KeyedBossBar createBossBar(NamespacedKey key, @Nullable String title,
            BarColor color, BarStyle style, BarFlag... flags) {
        KeyedBar bar = new KeyedBar(key, title, color, style, flags);
        if (keyedBars.putIfAbsent(key, bar) != null) {
            throw new IllegalArgumentException("A boss bar with the key " + key + " already exists");
        }
        return bar;
    }

    @Override
    public Iterator<KeyedBossBar> getBossBars() {
        return List.<KeyedBossBar>copyOf(keyedBars.values()).iterator();
    }

    @Override
    public @Nullable KeyedBossBar getBossBar(NamespacedKey key) {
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
    public List<Entity> selectEntities(CommandSender sender, String selector) {
        StringReader reader = new StringReader(selector);
        try {
            Selector parsed = Selector.parse(reader);
            if (reader.canRead()) {
                throw new IllegalArgumentException("Could not parse selector " + selector + ", trailing input");
            }
            SourceStack source = SourceStack.of(sender);
            return new ArrayList<>(parsed.find(sender, source.location(), source.executor()));
        } catch (CommandSyntaxException e) {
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
    public CommandSender createCommandSender(Consumer<? super Component> feedback) {
        return new FeedbackSender(this, feedback);
    }

    // A creator for a world that exists returns it.
    @Override
    public @Nullable World createWorld(WorldCreator creator) {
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
        return create(creator, false);
    }

    /** Makes a world that no plugin finds. */
    public World openTemporary(WorldCreator like) {
        NamespacedKey key = new NamespacedKey(TemporaryFiles.NAMESPACE, TemporaryFiles.PREFIX + UUID.randomUUID());
        WorldCreator creator = WorldCreator.ofKey(key).copy(like);
        World made = create(creator, true);
        if (made == null) {
            throw new IllegalStateException("The temporary world could not be made");
        }
        return made;
    }

    /** Removes a temporary world and its files. */
    public void closeTemporary(World world) {
        if (world instanceof MagnetiteWorld w && isOpen(w) && temporary.contains(w.rustId())
                && !(isPrimaryThread() && dropTemporary(w))) {
            closing.add(w);
        }
    }

    private boolean dropTemporary(MagnetiteWorld w) {
        Path folder = w.getWorldPath();
        if (!drop(w, false)) {
            return false;
        }
        Thread.ofVirtual().start(() -> TemporaryFiles.delete(folder));
        return true;
    }

    /** Tells whether Rust still runs a world. */
    public boolean isOpen(World world) {
        return world instanceof MagnetiteWorld w && worldMap.get(w.rustId()) == w;
    }

    private @Nullable World create(WorldCreator creator, boolean hidden) {
        // The generator may bring its biome provider and is asked about structures per chunk.
        ChunkGenerator generator = creator.generator();
        BiomeProvider provider = creator.biomeProvider();
        CreatorInfo info = CreatorInfo.of(creator);
        if (generator != null && provider == null) {
            provider = generator.getDefaultBiomeProvider(info);
        }
        int flags = GeneratorHost.flags(generator, provider);
        if (flags != 0 && !GeneratorHost.install()) {
            logger.warning("World " + creator.name() + " generates with the vanilla generator, the plugin"
                    + " generator could not be installed");
            generator = null;
            provider = null;
            flags = 0;
        }
        boolean structures = creator.generateStructures();
        byte[] input = new Wire.Writer()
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
        Wire.Reader reader = r.reader();
        MagnetiteWorld created = adopt(WorldRecord.read(reader));
        boolean needsSpawn = reader.hasMore() && reader.i32() != 0;
        if (flags != 0) {
            GeneratorHost.register(created.rustId(),
                    new WorldGeneration(created, generator, provider));
            if (generator != null) {
                created.getPopulators().addAll(generator.getDefaultPopulators(created));
            }
        }
        if (hidden) {
            temporary.add(created.rustId());
        } else {
            pluginManager.callEvent(new WorldInitEvent(created));
        }
        if (flags != 0 && needsSpawn) {
            GeneratorHost.spawn(created, created.rustId(), generator);
        }
        if (!hidden) {
            pluginManager.callEvent(new WorldLoadEvent(created));
        }
        return created;
    }

    @Override
    public @Nullable LootTable getLootTable(NamespacedKey key) {
        return KeyLootTable.find(key);
    }

    @Override
    @SuppressWarnings("deprecation")
    public ChunkGenerator.ChunkData createChunkData(World world) {
        return new LegacyChunkData(world.getMinHeight(), world.getMaxHeight());
    }

    @Override
    public boolean unloadWorld(String name, boolean save) {
        World w = getWorld(name);
        return w != null && unloadWorld(w, save);
    }

    // The overworld and worlds with players stay.
    @Override
    public boolean unloadWorld(World world, boolean save) {
        if (!(world instanceof MagnetiteWorld w) || worldMap.get(w.rustId()) != w || w.rustId() == 0) {
            return false;
        }
        if (!w.getPlayers().isEmpty()) {
            return false;
        }
        byte[] ask = new Wire.Writer().i32(ASK_UNLOAD).toBytes();
        if (HostCall.call(HostCall.WORLD_UNLOAD, w.rustId(), ask).code() == Abi.NOT_NOW) {
            throw new IllegalStateException("Cannot unload a world while worlds are being ticked");
        }
        if (!new WorldUnloadEvent(w).callEvent()) {
            return false;
        }
        return drop(w, save);
    }

    private boolean drop(MagnetiteWorld w, boolean save) {
        if (save) {
            w.saveValues();
        }
        byte[] input = new Wire.Writer().i32(save ? 1 : 0).toBytes();
        HostCall.Result r = HostCall.call(HostCall.WORLD_UNLOAD, w.rustId(), input);
        if (!r.ok()) {
            return false;
        }
        worldMap.remove(w.rustId(), w);
        temporary.remove(w.rustId());
        GeneratorHost.forget(w.rustId());
        return true;
    }

    // The first world answers for the server.
    @Override
    public int getSpawnLimit(SpawnCategory category) {
        return getWorlds().getFirst().getSpawnLimit(category);
    }

    @Override
    public int getTicksPerSpawns(SpawnCategory category) {
        return (int) getWorlds().getFirst().getTicksPerSpawns(category);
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

    /** Returns the keeper of every scoreboard. */
    MagnetiteScoreboardManager scoreboards() {
        return scoreboards;
    }

    @Override
    public Criteria getScoreboardCriteria(String name) {
        return CraftCriteria.of(name);
    }

    @Override
    public HelpMap getHelpMap() {
        return helpMap;
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, InventoryType type) {
        return made(owner, type, null);
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, InventoryType type, String title) {
        return made(owner, type, Text.fromLegacy(title));
    }

    @Override
    public Inventory createInventory(@Nullable InventoryHolder owner, InventoryType type, Component title) {
        return made(owner, type, title);
    }

    private static Inventory made(@Nullable InventoryHolder owner, InventoryType type, @Nullable Component title) {
        Preconditions.checkArgument(type.isCreatable(), "InventoryType.%s cannot be used to create a inventory", type);
        Inventory plain = new MagnetiteInventory(owner, type, type.getDefaultSize(), title);
        return switch (type) {
            case FURNACE, BLAST_FURNACE, SMOKER, BREWING -> TileInventories.typed(plain, owner);
            default -> plain;
        };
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
        return endEnabled;
    }

    @Override
    public boolean getAllowNether() {
        return netherEnabled;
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
        return config.bool("enforce-secure-profile", true) && getOnlineMode();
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
    public ServerLinks getServerLinks() {
        return MagnetiteServerLinks.live(config.string("bug-report-link", ""));
    }

    @Override
    public long getConnectionThrottle() {
        return Long.getLong("magnetite.connection-throttle", -1);
    }

    @Override
    public int getSpawnRadius() {
        return live.get(LiveSettings.SPAWN_PROTECTION);
    }

    @Override
    public void setSpawnRadius(int value) {
        live.set(LiveSettings.SPAWN_PROTECTION, value);
    }

    @Override
    public GameMode getDefaultGameMode() {
        return live.gameMode();
    }

    @Override
    public void setDefaultGameMode(GameMode mode) {
        Preconditions.checkArgument(mode != null, "GameMode cannot be null");
        live.gameMode(mode);
    }

    @Override
    public boolean forcesDefaultGameMode() {
        return config.bool("force-gamemode", false);
    }

    @Override
    public int getIdleTimeout() {
        return live.get(LiveSettings.IDLE_TIMEOUT);
    }

    @Override
    public void setIdleTimeout(int threshold) {
        live.set(LiveSettings.IDLE_TIMEOUT, threshold);
    }

    @Override
    public int getPauseWhenEmptyTime() {
        return live.get(LiveSettings.PAUSE_SECONDS);
    }

    @Override
    public void setPauseWhenEmptyTime(int seconds) {
        live.set(LiveSettings.PAUSE_SECONDS, seconds);
    }

    @Override
    public boolean isPaused() {
        return live.paused();
    }

    @Override
    public void allowPausing(Plugin plugin, boolean value) {
        live.allowPausing(plugin, value);
    }

    @Override
    public boolean isTickingWorlds() {
        return false;
    }

    @Override
    public String getMotd() {
        return Text.toLegacy(live.motd());
    }

    @Override
    public void setMotd(String motd) {
        live.motd(motd);
    }

    @Override
    public Component motd() {
        return live.motd();
    }

    // The status-contact-details property.
    @Override
    public @Nullable String getContact() {
        String contact = config.string("status-contact-details", "");
        return contact.isEmpty() ? null : contact;
    }

    @Override
    public void motd(Component motd) {
        live.motd(Objects.requireNonNull(motd, "motd"));
    }

    @Override
    public String getShutdownMessage() {
        return Text.toLegacy(shutdownMessage());
    }

    @Override
    public Component shutdownMessage() {
        return Component.translatable("multiplayer.disconnect.server_shutdown");
    }

    @Override
    public String getPermissionMessage() {
        return Text.toLegacy(permissionMessage());
    }

    @Override
    public Component permissionMessage() {
        return Component.text("I'm sorry, but you do not have permission to perform this command. "
                + "Please contact the server administrators if you believe that this is in error.", NamedTextColor.RED);
    }

    @Override
    public Path getLevelDirectory() {
        return worldContainer.toPath().resolve(System.getProperty("magnetite.level-name", MagnetiteWorld.NAME));
    }

    @Override
    public List<String> getInitialEnabledPacks() {
        return List.of(config.string("initial-enabled-packs", "vanilla").split(","));
    }

    @Override
    public List<String> getInitialDisabledPacks() {
        return List.of(config.string("initial-disabled-packs", "").split(","));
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
    public <T extends Keyed> @Nullable Tag<T> getTag(String registry, NamespacedKey tag, Class<T> clazz) {
        return MaterialTag.find(registry, tag, clazz);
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
        // Only proxy online mode asks the name cache.
        if (getServerConfig().isProxyOnlineMode()) {
            NameCache.Account found = accounts.resolve(name);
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
        // The name cache only.
        UUID known = accounts.uuidOf(name);
        return known == null ? null : accounts.get(known, null);
    }

    @Override
    public OfflinePlayer[] getOfflinePlayers() {
        Set<OfflinePlayer> out = new HashSet<>();
        for (UUID id : accounts.saved()) {
            out.add(getOfflinePlayer(id));
        }
        out.addAll(getOnlinePlayers());
        return out.toArray(new OfflinePlayer[0]);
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
        int[] live = setting(NO_SETTING, 0);
        return live == null ? whitelist : live[1] != 0;
    }

    @Override
    public void setWhitelist(boolean value) {
        pluginManager.callEventAnyThread(new WhitelistToggleEvent(value));
        whitelist = value;
        setting(1, value ? 1 : 0);
    }

    @Override
    public boolean isWhitelistEnforced() {
        int[] live = setting(NO_SETTING, 0);
        return live == null ? whitelistEnforced : live[2] != 0;
    }

    @Override
    public void setWhitelistEnforced(boolean value) {
        whitelistEnforced = value;
        setting(2, value ? 1 : 0);
    }

    @Override
    public void reloadWhitelist() {
        setting(3, 0);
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
        accounts.addressBans().addBan(address, null, (Date) null, null);
    }

    @Override
    public void banIP(InetAddress address) {
        accounts.addressBans().addBan(address, null, (Date) null, null);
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
        Player player = players.get(uuid);
        return player != null ? player : MagnetiteMob.byUuid(uuid);
    }

    @Override
    public void savePlayers() {
        live.savePlayers();
    }

    // Lifecycle requests that Rust owns

    /** Reloads plugins. */
    @Override
    public void reload() {
        if (blocksPluginReloading()) {
            throw new IllegalStateException(ReloadCommand.RELOADING_DISABLED_MESSAGE);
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
        for (BukkitWorker worker : scheduler.getActiveWorkers()) {
            Plugin plugin = worker.getOwner();
            logger.severe(String.format("Nag author(s): '%s' of '%s' about the following: %s",
                    plugin.getPluginMeta().getAuthors(), plugin.getPluginMeta().getDisplayName(),
                    "This plugin is not properly shutting down its async tasks when it is being reloaded.  "
                            + "This may cause conflicts with the newly loaded version of the plugin"));
        }
        // Bootstrappers run again with the plugins.
        Lifecycle.unregisterAll(BootstrapContext.class);
        pluginManager.loadPluginSet(pluginsFolder, adaptersFolder);
        pluginManager.callOnLoad();
        helpMap.clear();
        helpMap.initializeGeneralTopics();
        pluginManager.enablePlugins(PluginLoadOrder.STARTUP);
        pluginManager.enablePlugins(PluginLoadOrder.POSTWORLD);
        commands.fire(Plugin.class,
                ReloadableRegistrarEvent.Cause.RELOAD);
        BuiltInCommands.registerAfterPlugins(this);
        commands.announce();
        for (MagnetitePlayer player : players.online()) {
            player.updateCommands();
        }
        ServerHooks.announceSoftware(this);
        pluginManager.callEvent(new ServerLoadEvent(ServerLoadEvent.LoadType.RELOAD));
        pluginManager.updateEventFlags();
    }

    /** Returns how often plugins were reloaded. */
    public int reloadCount() {
        return reloadCount;
    }

    @Override
    public void reloadData() {
        // The data packs reload as the vanilla reload command does.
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
        DefaultPermissions.registerCorePermissions();
        VanillaCommands.registerPermissions();
    }

    @Override
    public boolean reloadCommandAliases() {
        File file = new File(worldContainer, "commands.yml");
        if (!file.isFile()) {
            return false;
        }
        for (String alias : getCommandAliases().keySet()) {
            commandMap.getKnownCommands().remove(alias.toLowerCase(Locale.ROOT));
        }
        try {
            YamlConfiguration loaded = new YamlConfiguration();
            loaded.load(file);
            commandsConfig = loaded;
        } catch (IOException | InvalidConfigurationException e) {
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

    // Recipes and advancements

    @Override
    public boolean addRecipe(@Nullable Recipe recipe) {
        return ServerRecipes.add(recipe);
    }

    @Override
    public boolean addRecipes(Iterable<Recipe> recipes) {
        Preconditions.checkArgument(recipes != null, "recipes cannot be null");
        boolean any = false;
        for (Recipe r : recipes) {
            any |= ServerRecipes.add(r);
        }
        return any;
    }

    @Override
    public boolean removeRecipe(NamespacedKey key) {
        return ServerRecipes.remove(key);
    }

    @Override
    public boolean removeRecipes(Iterable<NamespacedKey> keys) {
        boolean any = false;
        for (NamespacedKey k : keys) {
            any |= ServerRecipes.remove(k);
        }
        return any;
    }

    private final MagnetitePotionBrewer potionBrewer = new MagnetitePotionBrewer();
    private final MagnetiteDatapackManager datapackManager = new MagnetiteDatapackManager();

    @Override
    @SuppressWarnings({"deprecation", "removal"})
    public PotionBrewer getPotionBrewer() {
        return potionBrewer;
    }

    @Override
    public DatapackManager getDatapackManager() {
        return datapackManager;
    }

    @Override
    public MobGoals getMobGoals() {
        return MagnetiteMobGoals.INSTANCE;
    }

    @Override
    public StructureManager getStructureManager() {
        return MagnetiteStructureManager.INSTANCE;
    }

    @Override
    public EntityFactory getEntityFactory() {
        return MagnetiteEntityFactory.INSTANCE;
    }

    @Override
    public @Nullable Recipe getRecipe(NamespacedKey key) {
        return ServerRecipes.get(key);
    }

    // Crafting a matrix outside a menu.

    private static ItemOps.@Nullable Crafted craft(ItemStack @Nullable [] matrix) {
        Preconditions.checkArgument(matrix != null, "craftingMatrix must not be null");
        Preconditions.checkArgument(matrix.length == 9, "craftingMatrix must be an array of length 9");
        return ItemOps.craft(matrix);
    }

    @Override
    public @Nullable Recipe getCraftingRecipe(ItemStack[] craftingMatrix,
            World world) {
        ItemOps.Crafted crafted = craft(craftingMatrix);
        if (crafted == null) {
            return null;
        }
        NamespacedKey key = NamespacedKey.fromString(crafted.recipe());
        return key == null ? null : getRecipe(key);
    }

    @Override
    public ItemCraftResult craftItemResult(ItemStack[] craftingMatrix,
            World world) {
        Preconditions.checkArgument(world != null, "world cannot be null");
        return craftResult(craftingMatrix);
    }

    @Override
    public ItemCraftResult craftItemResult(ItemStack[] craftingMatrix,
            World world, Player player) {
        Preconditions.checkArgument(world != null, "world cannot be null");
        Preconditions.checkArgument(player != null, "player cannot be null");
        return craftResult(craftingMatrix);
    }

    private ItemCraftResult craftResult(ItemStack[] craftingMatrix) {
        ItemStack[] cells = craftingMatrix;
        ItemOps.Crafted crafted = craft(cells);
        ItemStack[] matrix = new ItemStack[craftingMatrix.length];
        List<ItemStack> overflow = new ArrayList<>();
        if (crafted == null) {
            for (int i = 0; i < matrix.length; i++) {
                matrix[i] = craftingMatrix[i] == null ? ItemStack.empty() : craftingMatrix[i].clone();
            }
            return new CraftResult(ItemStack.empty(), matrix, overflow);
        }
        // Each cell loses one item and its remainder takes the spot or overflows.
        for (int i = 0; i < matrix.length; i++) {
            ItemStack in = craftingMatrix[i] == null ? ItemStack.empty()
                    : craftingMatrix[i].clone();
            if (!in.isEmpty()) {
                in.setAmount(in.getAmount() - 1);
                if (in.getAmount() <= 0) {
                    in = ItemStack.empty();
                }
            }
            ItemStack rest = i < crafted.remaining().size() ? crafted.remaining().get(i)
                    : ItemStack.empty();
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

    private record CraftResult(ItemStack result, ItemStack[] matrix,
            List<ItemStack> overflow) implements ItemCraftResult {

        @Override
        public ItemStack getResult() {
            return result;
        }

        @Override
        public ItemStack[] getResultingMatrix() {
            return matrix.clone();
        }

        @Override
        public List<ItemStack> getOverflowItems() {
            return overflow;
        }
    }

    // Merchants, the tick manager, the icon and the resource pack

    @Override
    public Merchant createMerchant() {
        return new PluginMerchant(Component.translatable("entity.minecraft.villager"));
    }

    @Override
    public Merchant createMerchant(@Nullable Component title) {
        return new PluginMerchant(
                title == null ? Component.translatable("entity.minecraft.villager") : title);
    }

    @Override
    public Merchant createMerchant(@Nullable String title) {
        return createMerchant(title == null ? null : Text.fromLegacy(title));
    }

    private final MagnetiteTickManager tickManager = new MagnetiteTickManager();

    @Override
    public ServerTickManager getServerTickManager() {
        return tickManager;
    }

    @Override
    public MapView createMap(World world) {
        MapView view = MagnetiteMapView.create(world);
        if (view == null) {
            throw new IllegalStateException("Maps cannot be created before the world runs");
        }
        return view;
    }

    // A filled map at zoom two pointing at a place.
    private ItemStack explorer(World world, Location target, MapCursor.Type icon) {
        Wire.Writer w = new Wire.Writer().i32(9).i32(((MagnetiteWorld) world).rustId())
                .i32(target.getBlockX()).i32(target.getBlockZ()).text(icon.getKey().toString());
        HostCall.Result r = HostCall.call(HostCall.SERVER, 0, w.toBytes());
        ItemStack map = r.ok() ? ItemCodec.decode(r.reader().bytes()) : null;
        if (map == null) {
            throw new IllegalStateException("Maps cannot be created before the world runs");
        }
        return map;
    }

    @Override
    public ItemStack createExplorerMap(World world, Location location,
            StructureType structureType, int radius, boolean findUnexplored) {
        Preconditions.checkArgument(world != null, "World cannot be null");
        Preconditions.checkArgument(structureType != null, "StructureType cannot be null");
        MapCursor.Type icon = structureType.getMapIcon();
        Preconditions.checkArgument(icon != null, "Cannot create explorer maps for StructureType %s",
                structureType.getName());
        Location found = world.locateNearestStructure(location, structureType, radius, findUnexplored);
        if (found == null) {
            throw new IllegalStateException("Could not find a structure for " + structureType);
        }
        return explorer(world, found, icon);
    }

    @Override
    public @Nullable ItemStack createExplorerMap(World world, Location location,
            org.bukkit.generator.structure.StructureType structureType, MapCursor.Type mapIcon,
            int radius, boolean findUnexplored) {
        Preconditions.checkArgument(world != null, "World cannot be null");
        Preconditions.checkArgument(location != null, "Location cannot be null");
        Preconditions.checkArgument(structureType != null, "StructureType cannot be null");
        Preconditions.checkArgument(mapIcon != null, "mapIcon cannot be null");
        StructureSearchResult found =
                world.locateNearestStructure(location, structureType, radius, findUnexplored);
        return found == null ? null : explorer(world, found.getLocation(), mapIcon);
    }

    @Override
    public @Nullable ItemStack createExplorerMap(World world, Location location,
            Structure structure, MapCursor.Type mapIcon, int radius,
            boolean findUnexplored) {
        Preconditions.checkArgument(world != null, "World cannot be null");
        Preconditions.checkArgument(location != null, "Location cannot be null");
        Preconditions.checkArgument(structure != null, "Structure cannot be null");
        Preconditions.checkArgument(mapIcon != null, "mapIcon cannot be null");
        StructureSearchResult found = world.locateNearestStructure(location, structure, radius, findUnexplored);
        return found == null ? null : explorer(world, found.getLocation(), mapIcon);
    }

    @Override
    public @Nullable MapView getMap(int id) {
        return MagnetiteMapView.get(id);
    }

    @Override
    public ServerConfiguration getServerConfig() {
        // The proxy table of magnetite.toml stands for the Paper proxies settings.
        String proxy = System.getProperty("magnetite.proxy", "none");
        boolean enabled = !proxy.equals("none");
        boolean online = getOnlineMode();
        return new ServerConfiguration() {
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
        HostCall.call(HostCall.SERVER, 0,
                new Wire.Writer().i32(2).toBytes());
    }

    private volatile @Nullable MagnetiteServerIcon icon;
    private volatile boolean iconRead;

    @Override
    public CachedServerIcon getServerIcon() {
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
        MagnetiteServerIcon known = icon;
        return known == null ? MagnetiteServerIcon.NONE : known;
    }

    @Override
    public CachedServerIcon loadServerIcon(File file) throws Exception {
        return MagnetiteServerIcon.load(file);
    }

    @Override
    public CachedServerIcon loadServerIcon(BufferedImage image) throws Exception {
        return MagnetiteServerIcon.of(image);
    }

    @Override
    public @Nullable ResourcePack getServerResourcePack() {
        String url = getResourcePack();
        if (url.isEmpty()) {
            return null;
        }
        // A missing id comes from the url.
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
        return new ResourcePack() {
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
    public boolean hasRecipe(NamespacedKey key) {
        return ServerRecipes.get(key) != null;
    }

    @Override
    public Iterator<Recipe> recipeIterator() {
        return ServerRecipes.iterator();
    }

    @Override
    @SuppressWarnings("deprecation")
    public List<Recipe> getRecipesFor(ItemStack result) {
        List<Recipe> out = new ArrayList<>();
        for (Recipe r : ServerRecipes.all()) {
            ItemStack made = r.getResult();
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
        // Rust sends the recipe list again after every change.
    }

    @Override
    public @Nullable Advancement getAdvancement(NamespacedKey key) {
        return MagnetiteAdvancement.get(key);
    }

    @Override
    public Iterator<Advancement> advancementIterator() {
        return Collections.unmodifiableList(MagnetiteAdvancement.list()).iterator();
    }

    @Override
    public boolean dispatchCommand(CommandSender sender, String commandLine) {
        Preconditions.checkArgument(sender != null, "sender cannot be null");
        Preconditions.checkArgument(commandLine != null, "commandLine cannot be null");
        return runCommand(sender, SPACES.matcher(commandLine.strip()).replaceAll(" "));
    }

    private static String label(String line) {
        int space = line.indexOf(' ');
        return (space < 0 ? line : line.substring(0, space)).toLowerCase(Locale.ROOT);
    }

    /** Runs a line as it was typed. */
    boolean runCommand(CommandSender sender, String commandLine) {
        if (!isPrimaryThread()) {
            throw new IllegalStateException("Command dispatched off the Server thread " + commandLine);
        }
        PluginCosts.Span span = null;
        try {
            // A label may begin with a slash of its own.
            boolean slashed = commandLine.startsWith("/") && commandMap.getCommand(label(commandLine)) == null;
            String line = slashed ? commandLine.substring(1) : commandLine;
            int space = line.indexOf(' ');
            String label = label(line);
            // Brigadier commands get the raw line.
            Command target = commandMap.getCommand(label);
            if (target instanceof VanillaCommand) {
                return dispatchVanilla(sender, line);
            }
            if (target instanceof PluginIdentifiableCommand known && known.getPlugin() != null) {
                span = PluginCosts.begin(known.getPlugin().getName(), PluginCosts.Kind.OTHER);
            }
            String literal = commands.literal(label, target);
            if (literal != null) {
                commands.run(sender, space < 0 ? literal : literal + line.substring(space));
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
        } finally {
            PluginCosts.end(span);
        }
    }
}
