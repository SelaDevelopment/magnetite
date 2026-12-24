package dev.magnetite.bridge.plugin;

import com.destroystokyo.paper.exception.ServerEventException;
import com.destroystokyo.paper.exception.ServerPluginEnableDisableException;
import com.destroystokyo.paper.utils.PaperPluginLogger;
import dev.magnetite.bridge.EventFlags;
import dev.magnetite.bridge.EventKind;
import dev.magnetite.bridge.NativeTable;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.api.PluginCosts;
import dev.magnetite.bridge.base.AbstractPluginManager;
import dev.magnetite.bridge.generator.GeneratorHost;
import dev.magnetite.bridge.inventory.MenuViews;
import dev.magnetite.bridge.lifecycle.Lifecycle;
import dev.magnetite.bridge.server.Faults;
import dev.magnetite.bridge.server.GameEvent;
import dev.magnetite.bridge.server.Hooks;
import dev.magnetite.bridge.server.OwnHooks;
import dev.magnetite.bridge.server.ServerRecipes;
import dev.magnetite.bridge.vanilla.OwnEntities;
import io.papermc.paper.event.player.AsyncChatEvent;
import io.papermc.paper.event.player.ChatEvent;
import io.papermc.paper.plugin.PermissionManager;
import io.papermc.paper.plugin.configuration.PluginMeta;
import java.io.File;
import java.io.IOException;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.net.MalformedURLException;
import java.net.URL;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Collections;
import java.util.Deque;
import java.util.HashMap;
import java.util.HashSet;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Objects;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.bukkit.command.Command;
import org.bukkit.command.PluginCommand;
import org.bukkit.command.PluginCommandYamlParser;
import org.bukkit.command.PluginIdentifiableCommand;
import org.bukkit.command.TabCompleter;
import org.bukkit.event.Event;
import org.bukkit.event.EventHandler;
import org.bukkit.event.EventPriority;
import org.bukkit.event.HandlerList;
import org.bukkit.event.Listener;
import org.bukkit.event.player.PlayerChatEvent;
import org.bukkit.event.server.PluginDisableEvent;
import org.bukkit.event.server.PluginEnableEvent;
import org.bukkit.event.server.TabCompleteEvent;
import org.bukkit.permissions.Permissible;
import org.bukkit.permissions.Permission;
import org.bukkit.plugin.AuthorNagException;
import org.bukkit.plugin.EventExecutor;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.PluginLoadOrder;
import org.bukkit.plugin.PluginLoader;
import org.bukkit.plugin.RegisteredListener;
import org.bukkit.plugin.SimplePluginManager;
import org.bukkit.plugin.java.JavaPlugin;
import org.jspecify.annotations.Nullable;

/** Loads plugin jars, enables and disables them. */
@SuppressWarnings({"deprecation", "removal"})
public final class MagnetitePluginManager extends AbstractPluginManager {

    /** A loaded plugin and what the bridge knows about it. */
    private record Loaded(JavaPlugin plugin, MagnetitePluginClassLoader loader, boolean folia) {
    }

    private final PluginHost host;
    private final EventFlags flags;
    // Every handler list with the listeners of the last tick.
    private @Nullable List<HandlerList> watched;
    private RegisteredListener[][] seen = {};
    private final Logger logger;
    private final PermissionRegistry defaultPermissions;
    private volatile PermissionManager permissions;
    private final List<Loaded> plugins = new CopyOnWriteArrayList<>();
    private final Map<String, Loaded> lookup = new ConcurrentHashMap<>();
    private final Map<Plugin, Loaded> byPlugin = new ConcurrentHashMap<>();
    private final PluginLists lists;
    private final List<MagnetitePluginClassLoader> loaders = new CopyOnWriteArrayList<>();
    private final Map<String, MagnetitePluginClassLoader> loaderNames = new ConcurrentHashMap<>();
    private final AtomicInteger loaderGeneration = new AtomicInteger();
    private final MagnetitePluginClassLoader.Loaders loaderView = new MagnetitePluginClassLoader.Loaders() {
        @Override
        public @Nullable MagnetitePluginClassLoader byName(String name) {
            return loaderNames.get(key(name));
        }

        @Override
        public List<MagnetitePluginClassLoader> all() {
            return loaders;
        }

        @Override
        public int generation() {
            return loaderGeneration.get();
        }
    };

    /** A Paper plugin after its bootstrap. */
    private record Prepared(MagnetitePluginClassLoader loader, PaperBootstrap bootstrap) {
    }

    /** Creates the manager. */
    public MagnetitePluginManager(PluginHost host, EventFlags flags, Logger logger, SimplePluginManager front) {
        this.host = host;
        this.flags = flags;
        this.logger = logger;
        this.defaultPermissions = new PermissionRegistry(front);
        this.permissions = defaultPermissions;
        this.lists = new PluginLists(front);
    }

    private static String key(String name) {
        return name.toLowerCase(Locale.ROOT);
    }

    // Loading

    // Community adapter jars of the plugin set.
    private final Set<File> adapterJars = ConcurrentHashMap.newKeySet();
    private volatile @Nullable File adapterDataRoot;

    /** Loads the plugins and community adapters folders as one plugin set. */
    public Plugin[] loadPluginSet(File pluginsFolder, @Nullable File adaptersFolder) {
        File[] jars;
        if (pluginsFolder.isDirectory()) {
            jars = PluginScanner.jars(pluginsFolder);
        } else {
            logger.info("Plugins folder " + pluginsFolder.getPath() + " does not exist, no plugins loaded");
            jars = new File[0];
        }
        File[] adapters = adaptersFolder == null ? new File[0] : PluginScanner.adapterJars(adaptersFolder, logger);
        adapterDataRoot = pluginsFolder;
        adapterJars.clear();
        adapterJars.addAll(List.of(adapters));
        File[] all = new File[jars.length + adapters.length];
        System.arraycopy(jars, 0, all, 0, jars.length);
        System.arraycopy(adapters, 0, all, jars.length, adapters.length);
        Plugin[] loaded = loadPlugins(all);
        for (Plugin plugin : loaded) {
            if (isAdapter(plugin)) {
                logger.info("Loaded adapter " + plugin.getPluginMeta().getDisplayName() + " from "
                        + byPlugin.get(plugin).loader().file().getPath());
            }
        }
        return loaded;
    }

    /** Tells whether a plugin came from the community adapters folder. */
    public boolean isAdapter(Plugin plugin) {
        Loaded loaded = byPlugin.get(plugin);
        return loaded != null && adapterJars.contains(loaded.loader().file());
    }

    // The data folder of a candidate.
    private File dataRoot(PluginScanner.Candidate candidate) {
        File root = adapterDataRoot;
        return root != null && adapterJars.contains(candidate.file()) ? root : candidate.file().getParentFile();
    }

    @Override
    public Plugin[] loadPlugins(File directory) {
        if (!directory.isDirectory()) {
            logger.info("Plugins folder " + directory.getPath() + " does not exist, no plugins loaded");
            return new Plugin[0];
        }
        return loadPlugins(PluginScanner.jars(directory));
    }

    @Override
    public Plugin[] loadPlugins(File[] files) {
        dropRemoved();
        PluginScanner scanner = new PluginScanner(logger);
        List<PluginScanner.Candidate> read = scanner.read(files);
        // Paper plugins bootstrap first.
        List<PluginScanner.Candidate> paper = new ArrayList<>();
        for (PluginScanner.Candidate c : read) {
            if (c.paper() != null) {
                paper.add(c);
            }
        }
        Map<PluginScanner.Candidate, Prepared> prepared = new HashMap<>();
        for (PluginScanner.Candidate c : scanner.bootstrapOrder(paper)) {
            Prepared p = bootstrap(c);
            if (p != null) {
                prepared.put(c, p);
            }
        }
        if (!paper.isEmpty()) {
            host.afterBootstrap();
        }
        List<PluginScanner.Candidate> rest = new ArrayList<>();
        for (PluginScanner.Candidate c : read) {
            if (c.paper() == null || prepared.containsKey(c)) {
                rest.add(c);
            }
        }
        List<Plugin> loaded = new ArrayList<>();
        Set<PluginScanner.Candidate> created = new HashSet<>();
        for (PluginScanner.Candidate candidate : scanner.order(rest, new HashSet<>(lookup.keySet()))) {
            JavaPlugin plugin = instantiate(candidate, prepared.get(candidate));
            if (plugin != null) {
                loaded.add(plugin);
                created.add(candidate);
            }
        }
        // Bootstrapped plugins that were never created release their loaders.
        for (Map.Entry<PluginScanner.Candidate, Prepared> e : prepared.entrySet()) {
            if (!created.contains(e.getKey())) {
                discard(e.getValue().loader());
            }
        }
        return loaded.toArray(new Plugin[0]);
    }

    private void registerLoader(MagnetitePluginClassLoader loader) {
        loaders.add(loader);
        PluginDescriptionFile description = loader.description();
        loaderNames.putIfAbsent(key(description.getName()), loader);
        for (String provided : description.getProvides()) {
            loaderNames.putIfAbsent(key(provided), loader);
        }
        loaderGeneration.incrementAndGet();
    }

    private void hide(MagnetitePluginClassLoader loader) {
        loaders.remove(loader);
        loaderNames.values().removeIf(l -> l == loader);
        loaderGeneration.incrementAndGet();
    }

    // Forgets the plugins another plugin took off the server's list.
    private void dropRemoved() {
        if (lists.size() == plugins.size()) {
            return;
        }
        for (Loaded loaded : plugins) {
            if (!lists.holds(loaded.plugin())) {
                plugins.remove(loaded);
                byPlugin.remove(loaded.plugin());
                lookup.values().removeIf(l -> l == loaded);
                lists.remove(loaded.plugin());
                hide(loaded.loader());
            }
        }
    }

    private void discard(MagnetitePluginClassLoader loader) {
        hide(loader);
        try {
            loader.close();
        } catch (IOException ignored) {
            // Nothing else to release.
        }
    }

    // Builds the class loader with the loader libraries and runs the bootstrapper.
    private @Nullable Prepared bootstrap(PluginScanner.Candidate candidate) {
        PaperPluginMeta meta = Objects.requireNonNull(candidate.paper());
        String name = meta.getName();
        if (lookup.containsKey(key(name)) || loaderNames.containsKey(key(name))) {
            logger.severe("Could not load " + candidate.file().getPath() + ", a plugin named " + name + " is already loaded");
            return null;
        }
        File dataFolder = new File(dataRoot(candidate), name);
        ClassLoader server = MagnetitePluginManager.class.getClassLoader();
        PaperBootstrap bootstrap = new PaperBootstrap(meta, candidate.file(), dataFolder);
        MagnetitePluginClassLoader loader;
        try {
            loader = new MagnetitePluginClassLoader(host.server(), candidate.file(), dataFolder, candidate.description(),
                    meta, PaperPluginLogger.getLogger((PluginMeta) meta), server, List.of(), loaderView);
        } catch (IOException e) {
            logger.log(Level.SEVERE, "Could not load " + candidate.file().getPath(), e);
            return null;
        }
        try {
            loader.addLibraries(bootstrap.classpath(server));
            registerLoader(loader);
            bootstrap.bootstrap(loader);
            return new Prepared(loader, bootstrap);
        } catch (Throwable t) {
            logger.log(Level.SEVERE, "Could not bootstrap " + candidate.file().getPath(), rootCause(t));
            discard(loader);
            return null;
        }
    }

    @Override
    public @Nullable Plugin loadPlugin(File file) throws InvalidPluginException {
        Plugin[] loaded = loadPlugins(new File[] {file});
        if (loaded.length == 0) {
            throw new InvalidPluginException("Could not load " + file.getPath() + ", see the log for the cause");
        }
        return loaded[0];
    }

    private @Nullable JavaPlugin instantiate(PluginScanner.Candidate candidate, @Nullable Prepared prepared) {
        PluginDescriptionFile description = candidate.description();
        String name = description.getName();
        if (lookup.containsKey(key(name))) {
            logger.severe("Could not load " + candidate.file().getPath() + ", a plugin named " + name + " is already loaded");
            return null;
        }
        if (prepared != null) {
            return create(candidate, prepared.loader(), () -> prepared.bootstrap().createPlugin(prepared.loader()));
        }
        Set<String> hardDepends = new HashSet<>();
        for (String dep : description.getDepend()) {
            hardDepends.add(key(dep));
        }
        Set<MagnetitePluginClassLoader> visible = new LinkedHashSet<>();
        for (String dep : PluginScanner.dependencyNames(candidate)) {
            Loaded found = lookup.get(dep);
            if (found != null) {
                visible.add(found.loader());
                visible.addAll(found.loader().dependencies());
            } else if (hardDepends.contains(dep)) {
                logger.severe("Could not load " + candidate.file().getPath() + ", dependency " + dep + " is not loaded");
                return null;
            }
        }
        File dataFolder = new File(dataRoot(candidate), name);
        Logger pluginLogger = PaperPluginLogger.getLogger((PluginMeta) description);
        MagnetitePluginClassLoader loader;
        try {
            loader = new MagnetitePluginClassLoader(host.server(), candidate.file(), dataFolder, description, null,
                    pluginLogger, MagnetitePluginManager.class.getClassLoader(), new ArrayList<>(visible), loaderView);
        } catch (IOException e) {
            logger.log(Level.SEVERE, "Could not load " + candidate.file().getPath(), e);
            return null;
        }
        // Libraries from plugin.yml join the plugin class path before its classes load.
        File root = dataRoot(candidate);
        File server = root.getParentFile();
        File libraries = new File(server == null ? root : server, "libraries");
        List<URL> jars = new ArrayList<>();
        for (File library : PluginLibraries.resolve(description.getLibraries(), libraries, logger)) {
            try {
                jars.add(library.toURI().toURL());
            } catch (MalformedURLException e) {
                logger.log(Level.WARNING, "Bad library path " + library, e);
            }
        }
        loader.addLibraries(jars);
        registerLoader(loader);
        return create(candidate, loader, () -> {
            Class<?> main;
            try {
                main = Class.forName(description.getMain(), true, loader);
            } catch (ClassNotFoundException e) {
                throw new InvalidPluginException("Cannot find main class " + description.getMain(), e);
            }
            if (!JavaPlugin.class.isAssignableFrom(main)) {
                throw new InvalidPluginException("Main class " + description.getMain() + " does not extend JavaPlugin");
            }
            return main.asSubclass(JavaPlugin.class).getDeclaredConstructor().newInstance();
        });
    }

    @FunctionalInterface
    private interface Creator {
        JavaPlugin create() throws Exception;
    }

    // Creates the plugin instance and records it.
    private @Nullable JavaPlugin create(PluginScanner.Candidate candidate, MagnetitePluginClassLoader loader,
            Creator creator) {
        PluginDescriptionFile description = candidate.description();
        String name = description.getName();
        try {
            JavaPlugin plugin = creator.create();
            if (loader.getPlugin() != plugin) {
                throw new InvalidPluginException("Main class " + description.getMain() + " was not created by its class loader");
            }
            Loaded loaded = new Loaded(plugin, loader, candidate.folia());
            lists.add(plugin);
            plugins.add(loaded);
            byPlugin.put(plugin, loaded);
            lookup.put(key(name), loaded);
            for (String provided : description.getProvides()) {
                lookup.putIfAbsent(key(provided), loaded);
            }
            return plugin;
        } catch (Throwable t) {
            logger.log(Level.SEVERE, "Could not load " + candidate.file().getPath(), rootCause(t));
            discard(loader);
            return null;
        }
    }

    private static Throwable rootCause(Throwable t) {
        return t instanceof InvocationTargetException ite && ite.getCause() != null ? ite.getCause() : t;
    }

    /** Calls onLoad on every loaded plugin. */
    public void callOnLoad() {
        for (Loaded loaded : plugins) {
            JavaPlugin plugin = loaded.plugin();
            try {
                plugin.getLogger().info((isAdapter(plugin) ? "Loading adapter " : "Loading ")
                        + plugin.getPluginMeta().getDisplayName());
                plugin.onLoad();
            } catch (Throwable t) {
                logger.log(Level.SEVERE, t.getMessage() + " initializing " + plugin.getPluginMeta().getDisplayName()
                        + " (Is it up to date?)", t);
            }
        }
    }

    /** Enables every loaded plugin of one load order phase. */
    public void enablePlugins(PluginLoadOrder phase) {
        for (Loaded loaded : plugins) {
            if (loaded.plugin().getDescription().getLoad() == phase) {
                enablePlugin(loaded.plugin());
            }
        }
    }

    // Enable and disable

    @Override
    public void enablePlugin(Plugin plugin) {
        if (plugin.isEnabled()) {
            return;
        }
        if (!(plugin instanceof JavaPlugin javaPlugin)) {
            throw new IllegalArgumentException("Only JavaPlugin instances can be enabled");
        }
        plugin.getLogger().info("Enabling " + plugin.getPluginMeta().getDisplayName());
        List<Command> commands = PluginCommandYamlParser.parse(plugin);
        if (!commands.isEmpty()) {
            host.server().getCommandMap().registerAll(plugin.getName(), commands);
        }
        for (Permission perm : plugin.getDescription().getPermissions()) {
            try {
                addPermission(perm);
            } catch (IllegalArgumentException e) {
                logger.log(Level.WARNING, "Plugin " + plugin.getName() + " tried to register permission "
                        + perm.getName() + " but it is already registered", e);
            }
        }
        try {
            javaPlugin.setEnabled(true);
        } catch (Throwable t) {
            logger.log(Level.SEVERE, "Error occurred while enabling " + plugin.getPluginMeta().getDisplayName()
                    + " (Is it up to date?)", t);
            Faults.report(new ServerPluginEnableDisableException(t, plugin));
            disablePlugin(plugin);
            return;
        }
        callEvent(new PluginEnableEvent(plugin));
        updateEventFlags();
    }

    @Override
    public void disablePlugin(Plugin plugin) {
        if (!plugin.isEnabled()) {
            return;
        }
        plugin.getLogger().info("Disabling " + plugin.getPluginMeta().getDisplayName());
        try {
            callEvent(new PluginDisableEvent(plugin));
        } catch (Throwable t) {
            logger.log(Level.SEVERE, "Error while announcing the disable of " + plugin.getName(), t);
        }
        try {
            if (plugin instanceof JavaPlugin javaPlugin) {
                javaPlugin.setEnabled(false);
            }
        } catch (Throwable t) {
            logger.log(Level.SEVERE, "Error occurred while disabling " + plugin.getPluginMeta().getDisplayName(), t);
            Faults.report(new ServerPluginEnableDisableException(t, plugin));
        }
        host.releasePlugin(plugin);
        Lifecycle.unregister(plugin);
        HandlerList.unregisterAll(plugin);
        updateEventFlags();
    }

    // Plugin loaders cannot be registered any more.
    @Override
    public void registerInterface(Class<? extends PluginLoader> loader) {
        throw new UnsupportedOperationException();
    }

    @Override
    public void disablePlugins() {
        List<Loaded> snapshot = new ArrayList<>(plugins);
        for (int i = snapshot.size() - 1; i >= 0; i--) {
            disablePlugin(snapshot.get(i).plugin());
        }
    }

    @Override
    public void clearPlugins() {
        disablePlugins();
        HandlerList.unregisterAll();
        for (Loaded loaded : plugins) {
            try {
                loaded.loader().close();
            } catch (IOException e) {
                logger.log(Level.WARNING, "Could not close the class loader of " + loaded.plugin().getName(), e);
            }
        }
        plugins.clear();
        lists.clear();
        loaders.clear();
        loaderNames.clear();
        loaderGeneration.incrementAndGet();
        lookup.clear();
        byPlugin.clear();
        permissions.clearPermissions();
        updateEventFlags();
    }

    // Queries

    @Override
    public @Nullable Plugin getPlugin(String name) {
        dropRemoved();
        Loaded loaded = lookup.get(key(name.replace(' ', '_')));
        return loaded == null ? null : loaded.plugin();
    }

    @Override
    public Plugin[] getPlugins() {
        dropRemoved();
        List<Plugin> out = new ArrayList<>(plugins.size());
        for (Loaded loaded : plugins) {
            out.add(loaded.plugin());
        }
        return out.toArray(new Plugin[0]);
    }

    @Override
    public boolean isPluginEnabled(String name) {
        Plugin plugin = getPlugin(name);
        return plugin != null && plugin.isEnabled();
    }

    @Override
    public boolean isPluginEnabled(@Nullable Plugin plugin) {
        dropRemoved();
        return plugin != null && byPlugin.containsKey(plugin) && plugin.isEnabled();
    }

    /** Tells whether a plugin declared folia-supported. */
    public boolean isRegionThreaded(Plugin plugin) {
        Loaded loaded = byPlugin.get(plugin);
        return loaded != null && loaded.folia();
    }

    @Override
    public boolean isTransitiveDependency(PluginMeta plugin, PluginMeta dependency) {
        String target = key(dependency.getName());
        Deque<String> pending = new ArrayDeque<>();
        Set<String> seen = new HashSet<>();
        pending.add(key(plugin.getName()));
        while (!pending.isEmpty()) {
            Loaded current = lookup.get(pending.poll());
            if (current == null) {
                continue;
            }
            for (String dep : current.plugin().getPluginMeta().getPluginDependencies()) {
                String depKey = key(dep);
                if (depKey.equals(target)) {
                    return true;
                }
                if (seen.add(depKey)) {
                    pending.add(depKey);
                }
            }
        }
        return false;
    }

    @Override
    public boolean useTimings() {
        return false;
    }

    // Events

    @Override
    public void callEvent(Event event) {
        if (event.isAsynchronous()) {
            if (ServerThread.isCurrent()) {
                throw new IllegalStateException(event.getEventName() + " may only be triggered asynchronously.");
            }
        } else if (!ServerThread.isCurrent() && !host.isStopping()) {
            throw new IllegalStateException(event.getEventName() + " may only be triggered synchronously.");
        }
        fire(event);
    }

    /** Calls an event on the current thread without the async thread check. */
    public void callEventAnyThread(Event event) {
        fire(event);
    }

    private void fire(Event event) {
        for (RegisteredListener registration : event.getHandlers().getRegisteredListeners()) {
            if (!registration.getPlugin().isEnabled()) {
                continue;
            }
            PluginCosts.Span span = PluginCosts.begin(registration.getPlugin().getName(), PluginCosts.Kind.EVENT);
            try {
                registration.callEvent(event);
            } catch (AuthorNagException nag) {
                Plugin plugin = registration.getPlugin();
                if (plugin.isNaggable()) {
                    plugin.setNaggable(false);
                    logger.log(Level.SEVERE, "Nag author(s) of " + plugin.getName() + " of " + nag.getMessage());
                }
            } catch (Throwable t) {
                logger.log(Level.SEVERE, "Could not pass event " + event.getEventName() + " to "
                        + registration.getPlugin().getPluginMeta().getDisplayName(), t);
                Faults.report(new ServerEventException(t, registration.getPlugin(), registration.getListener(), event));
            } finally {
                PluginCosts.end(span);
            }
        }
    }

    @Override
    public void registerEvents(Listener listener, Plugin plugin) {
        if (!plugin.isEnabled()) {
            throw new IllegalPluginAccessException("Plugin attempted to register " + listener + " while not enabled");
        }
        for (Map.Entry<Class<? extends Event>, Set<RegisteredListener>> entry
                : createRegisteredListeners(listener, plugin).entrySet()) {
            handlerList(entry.getKey()).registerAll(entry.getValue());
        }
        updateEventFlags();
    }

    @Override
    public void registerEvent(Class<? extends Event> event, Listener listener, EventPriority priority,
            EventExecutor executor, Plugin plugin) {
        registerEvent(event, listener, priority, executor, plugin, false);
    }

    @Override
    public void registerEvent(Class<? extends Event> event, Listener listener, EventPriority priority,
            EventExecutor executor, Plugin plugin, boolean ignoreCancelled) {
        if (!plugin.isEnabled()) {
            throw new IllegalPluginAccessException("Plugin attempted to register " + event + " while not enabled");
        }
        handlerList(event).register(new RegisteredListener(listener, executor, priority, plugin, ignoreCancelled));
        updateEventFlags();
    }

    /** Builds one registered listener per EventHandler method. */
    public static Map<Class<? extends Event>, Set<RegisteredListener>> createRegisteredListeners(Listener listener,
            Plugin plugin) {
        Map<Class<? extends Event>, Set<RegisteredListener>> out = new HashMap<>();
        Set<Method> methods = new LinkedHashSet<>();
        try {
            methods.addAll(List.of(listener.getClass().getMethods()));
            methods.addAll(List.of(listener.getClass().getDeclaredMethods()));
        } catch (NoClassDefFoundError e) {
            plugin.getLogger().severe("Plugin " + plugin.getName() + " has failed to register events for "
                    + listener.getClass() + " because " + e.getMessage() + " does not exist.");
            return out;
        }
        for (Method method : methods) {
            EventHandler handler = method.getAnnotation(EventHandler.class);
            if (handler == null || method.isBridge() || method.isSynthetic()) {
                continue;
            }
            Class<?>[] params = method.getParameterTypes();
            if (params.length != 1 || !Event.class.isAssignableFrom(params[0])) {
                plugin.getLogger().severe(plugin.getName() + " attempted to register an invalid EventHandler method signature "
                        + method.toGenericString() + " in " + listener.getClass());
                continue;
            }
            Class<? extends Event> eventClass = params[0].asSubclass(Event.class);
            EventExecutor executor = EventExecutor.create(method, eventClass);
            out.computeIfAbsent(eventClass, k -> new LinkedHashSet<>())
                    .add(new RegisteredListener(listener, executor, handler.priority(), plugin, handler.ignoreCancelled()));
        }
        return out;
    }

    private static HandlerList handlerList(Class<? extends Event> type) {
        Class<? extends Event> owner = registrationClass(type);
        try {
            Method method = owner.getDeclaredMethod("getHandlerList");
            method.setAccessible(true);
            if (!Modifier.isStatic(method.getModifiers())) {
                throw new IllegalAccessException("getHandlerList must be static");
            }
            return (HandlerList) method.invoke(null);
        } catch (ReflectiveOperationException e) {
            throw new IllegalPluginAccessException("Error while registering listener for event type " + type + " " + e);
        }
    }

    private static Class<? extends Event> registrationClass(Class<? extends Event> type) {
        try {
            type.getDeclaredMethod("getHandlerList");
            return type;
        } catch (NoSuchMethodException e) {
            Class<?> parent = type.getSuperclass();
            if (parent != null && !parent.equals(Event.class) && Event.class.isAssignableFrom(parent)) {
                return registrationClass(parent.asSubclass(Event.class));
            }
            throw new IllegalPluginAccessException("Unable to find handler list for event " + type.getName()
                    + ". Static getHandlerList method required!");
        }
    }

    /** Writes the event flags again when a plugin changed a handler list. */
    public void tickEventFlags(long tick) {
        // The other sources change rarely.
        boolean changed = tick % 10 == 0;
        List<HandlerList> lists = watched;
        if (lists == null) {
            lists = everyList();
            watched = lists;
            seen = new RegisteredListener[lists.size()][];
        }
        for (int i = 0; i < seen.length; i++) {
            // A list makes a new array for every change.
            RegisteredListener[] now = lists.get(i).getRegisteredListeners();
            if (now != seen[i]) {
                seen[i] = now;
                changed = true;
            }
        }
        if (changed) {
            updateEventFlags();
        }
    }

    private static List<HandlerList> everyList() {
        Set<HandlerList> lists = Collections.newSetFromMap(new IdentityHashMap<>());
        for (EventKind kind : EventKind.values()) {
            lists.add(kind.handlers());
        }
        for (GameEvent event : GameEvent.values()) {
            event.lists().forEach(list -> lists.add(list.get()));
        }
        for (Hooks.Hook hook : Hooks.all()) {
            hook.lists().forEach(list -> lists.add(list.get()));
        }
        lists.add(AsyncChatEvent.getHandlerList());
        lists.add(ChatEvent.getHandlerList());
        lists.add(PlayerChatEvent.getHandlerList());
        lists.add(TabCompleteEvent.getHandlerList());
        lists.remove(null);
        return List.copyOf(lists);
    }

    /** Recomputes the flag byte of every event kind and writes those that changed. */
    public void updateEventFlags() {
        synchronized (flags) {
            writeEventFlags();
        }
    }

    private void writeEventFlags() {
        for (EventKind kind : EventKind.values()) {
            // A version 1 table has fewer flag bytes.
            if (kind.index() < flags.kindCount()) {
                flags.update(kind.index(), computeFlags(kind));
            }
        }
        if (flags.kindCount() >= NativeTable.V3_KINDS) {
            for (GameEvent event : GameEvent.values()) {
                // An older table has no flag byte for the newer kinds.
                if (event.id() >= flags.kindCount()) {
                    continue;
                }
                int bits = 0;
                for (var list : event.lists()) {
                    bits |= listenerBits(list.get());
                }
                // The bridge itself reads the tags again.
                if (event == GameEvent.DATA_RELOAD) {
                    bits |= EventFlags.HAS_ANY;
                }
                if (event == GameEvent.PREPARE_RESULT && MenuViews.ownResults()) {
                    bits |= EventFlags.HAS_ANY | EventFlags.HAS_LEGACY | EventFlags.NEEDS_RESULT;
                }
                if (event == GameEvent.RECIPE_CHOICE
                        && ServerRecipes.hasPredicates()) {
                    bits |= EventFlags.HAS_ANY | EventFlags.HAS_LEGACY | EventFlags.NEEDS_RESULT;
                }
                if (event == GameEvent.CHUNK_POPULATE
                        && GeneratorHost.oldPopulators()) {
                    bits |= EventFlags.HAS_ANY | EventFlags.HAS_LEGACY;
                }
                // Pack status, pack callbacks and dialog callbacks run without listeners.
                if (event == GameEvent.RESOURCE_PACK_STATUS || event == GameEvent.CUSTOM_CLICK) {
                    bits |= EventFlags.HAS_ANY;
                }
                flags.update(event.id(), (byte) bits);
            }
            for (Hooks.Hook hook : Hooks.all()) {
                if (hook.id() < flags.kindCount()) {
                    int bits = 0;
                    for (var list : hook.lists()) {
                        bits |= listenerBits(list.get());
                    }
                    // Entity classes of plugins need no listener.
                    if (hook.id() == OwnHooks.OWN_ENTITY && VanillaMode.ready() && OwnEntities.asked()) {
                        bits |= EventFlags.HAS_ANY | EventFlags.HAS_LEGACY | EventFlags.NEEDS_RESULT;
                    }
                    flags.update(hook.id(), (byte) bits);
                }
            }
        }
    }

    private byte computeFlags(EventKind kind) {
        int bits = listenerBits(kind.handlers());
        switch (kind) {
            case JOIN, QUIT -> bits |= EventFlags.HAS_ANY;
            case CHAT -> {
                bits |= listenerBits(AsyncChatEvent.getHandlerList());
                bits |= listenerBits(ChatEvent.getHandlerList());
                bits |= listenerBits(PlayerChatEvent.getHandlerList());
            }
            case COMMAND -> bits |= commandBits(false);
            case TAB_COMPLETE -> {
                bits |= listenerBits(TabCompleteEvent.getHandlerList());
                bits |= commandBits(true);
            }
            case PLUGIN_MESSAGE -> {
                for (String channel : host.server().getMessenger().getIncomingChannels()) {
                    for (var registration : host.server().getMessenger().getIncomingChannelRegistrations(channel)) {
                        bits |= EventFlags.HAS_ANY;
                        if (!isRegionThreaded(registration.getPlugin())) {
                            bits |= EventFlags.HAS_LEGACY;
                        }
                    }
                }
            }
            default -> {
                // Listeners alone decide.
            }
        }
        return (byte) bits;
    }

    private int listenerBits(@Nullable HandlerList handlers) {
        int bits = 0;
        if (handlers == null) {
            return bits;
        }
        for (RegisteredListener listener : handlers.getRegisteredListeners()) {
            bits |= EventFlags.HAS_ANY;
            if (!isRegionThreaded(listener.getPlugin())) {
                bits |= EventFlags.HAS_LEGACY;
            }
            if (listener.getPriority() != EventPriority.MONITOR) {
                bits |= EventFlags.NEEDS_RESULT;
            }
        }
        return bits;
    }

    // Plugin commands run in Java.
    private int commandBits(boolean completers) {
        int bits = 0;
        Collection<Command> commands = host.server().getCommandMap().getKnownCommands().values();
        for (Command command : commands) {
            if (!(command instanceof PluginIdentifiableCommand owned)) {
                continue;
            }
            if (completers && command instanceof PluginCommand plain
                    && plain.getTabCompleter() == null && !(plain.getExecutor() instanceof TabCompleter)) {
                continue;
            }
            bits |= EventFlags.HAS_ANY | EventFlags.NEEDS_RESULT;
            Plugin owner = owned.getPlugin();
            if (owner == null || !isRegionThreaded(owner)) {
                bits |= EventFlags.HAS_LEGACY;
            }
        }
        return bits;
    }

    // Permissions

    @Override
    public @Nullable Permission getPermission(String name) {
        return permissions.getPermission(name);
    }

    @Override
    public void addPermission(Permission perm) {
        permissions.addPermission(perm);
    }

    @Override
    public void addPermissions(List<Permission> perms) {
        permissions.addPermissions(perms);
    }

    @Override
    public void removePermission(Permission perm) {
        permissions.removePermission(perm);
    }

    @Override
    public void removePermission(String name) {
        permissions.removePermission(name);
    }

    @Override
    public Set<Permission> getDefaultPermissions(boolean op) {
        return permissions.getDefaultPermissions(op);
    }

    @Override
    public void recalculatePermissionDefaults(Permission perm) {
        permissions.recalculatePermissionDefaults(perm);
    }

    @Override
    public void subscribeToPermission(String permission, Permissible permissible) {
        permissions.subscribeToPermission(permission, permissible);
    }

    @Override
    public void unsubscribeFromPermission(String permission, Permissible permissible) {
        permissions.unsubscribeFromPermission(permission, permissible);
    }

    @Override
    public Set<Permissible> getPermissionSubscriptions(String permission) {
        return permissions.getPermissionSubscriptions(permission);
    }

    @Override
    public void subscribeToDefaultPerms(boolean op, Permissible permissible) {
        permissions.subscribeToDefaultPerms(op, permissible);
    }

    @Override
    public void unsubscribeFromDefaultPerms(boolean op, Permissible permissible) {
        permissions.unsubscribeFromDefaultPerms(op, permissible);
    }

    @Override
    public Set<Permissible> getDefaultPermSubscriptions(boolean op) {
        return permissions.getDefaultPermSubscriptions(op);
    }

    @Override
    public Set<Permission> getPermissions() {
        return permissions.getPermissions();
    }

    @Override
    public void clearPermissions() {
        permissions.clearPermissions();
    }

    @Override
    public void overridePermissionManager(Plugin plugin, @Nullable PermissionManager permissionManager) {
        this.permissions = permissionManager != null ? permissionManager : defaultPermissions;
    }
}
