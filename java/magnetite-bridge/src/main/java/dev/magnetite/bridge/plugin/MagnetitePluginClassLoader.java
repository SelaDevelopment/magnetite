package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.VanillaMode;
import dev.magnetite.bridge.entity.EntityClasses;
import dev.magnetite.bridge.world.BlockDataClasses;
import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.provider.classloader.ConfiguredPluginClassLoader;
import io.papermc.paper.plugin.provider.classloader.PluginClassLoaderGroup;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.net.URL;
import java.net.URLClassLoader;
import java.security.CodeSigner;
import java.security.CodeSource;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Deque;
import java.util.Enumeration;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.jar.JarFile;
import java.util.jar.Manifest;
import java.util.logging.Logger;
import org.bukkit.Server;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.java.JavaPlugin;
import org.jspecify.annotations.Nullable;

/** Class loader of one plugin jar. */
public final class MagnetitePluginClassLoader extends URLClassLoader implements ConfiguredPluginClassLoader {

    static {
        ClassLoader.registerAsParallelCapable();
    }

    private static final String STACK_CLASS = "org.bukkit.craftbukkit.inventory.CraftItemStack";

    /** Finds the loaders of other plugins. */
    interface Loaders {
        /** Returns the loader of a plugin name or provided name. */
        @Nullable MagnetitePluginClassLoader byName(String name);

        /** Returns every plugin loader. */
        List<MagnetitePluginClassLoader> all();

        /** Changes whenever a loader joins or leaves. */
        int generation();
    }

    private final Server server;
    private final File file;
    private final File dataFolder;
    private final PluginDescriptionFile description;
    private final @Nullable PaperPluginMeta paper;
    private final Logger logger;
    private final List<MagnetitePluginClassLoader> dependencies;
    private final Loaders loaders;
    private final Set<String> warnedUndeclared = ConcurrentHashMap.newKeySet();
    private final ApiRewriter rewriter;
    private final @Nullable Manifest manifest;
    private final URL jarUrl;
    private volatile @Nullable URLClassLoader libraries;
    private volatile @Nullable JavaPlugin plugin;
    private volatile List<MagnetitePluginClassLoader> access = List.of();
    private volatile int accessGeneration = -1;

    /** Opens a plugin jar. */
    MagnetitePluginClassLoader(Server server, File file, File dataFolder, PluginDescriptionFile description,
            @Nullable PaperPluginMeta paper, Logger logger, ClassLoader parent,
            List<MagnetitePluginClassLoader> dependencies, Loaders loaders) throws IOException {
        super(description.getName(), new URL[] {file.toURI().toURL()}, parent);
        this.server = server;
        this.file = file;
        this.dataFolder = dataFolder;
        this.description = description;
        this.paper = paper;
        this.logger = logger;
        this.dependencies = List.copyOf(dependencies);
        this.loaders = loaders;
        PluginAge age = PluginAge.of(paper != null ? paper.getAPIVersion() : description.getAPIVersion());
        if (age.numbered()) {
            logger.info("No api-version of 1.13 or newer in plugin.yml, so this plugin gets the numbered materials");
        }
        this.rewriter = new ApiRewriter(parent, age);
        this.jarUrl = file.toURI().toURL();
        try (JarFile jar = new JarFile(file)) {
            this.manifest = jar.getManifest();
        }
    }

    /** Adds library jars. */
    void addLibraries(List<URL> jars) {
        if (jars.isEmpty()) {
            return;
        }
        if (paper == null) {
            for (URL jar : jars) {
                addURL(jar);
            }
            return;
        }
        URLClassLoader old = libraries;
        List<URL> all = new ArrayList<>(old == null ? List.of() : List.of(old.getURLs()));
        all.addAll(jars);
        libraries = new URLClassLoader(description.getName() + " libraries", all.toArray(new URL[0]), getParent());
    }

    /** Returns the paper-plugin.yml of this plugin. */
    @Nullable PaperPluginMeta paper() {
        return paper;
    }

    PluginDescriptionFile description() {
        return description;
    }

    /** Returns the plugin jar. */
    File file() {
        return file;
    }

    File dataFolder() {
        return dataFolder;
    }

    // Reads the class from the jar.
    @Override
    protected Class<?> findClass(String name) throws ClassNotFoundException {
        String path = name.replace('.', '/') + ".class";
        URL url = findResource(path);
        if (url == null) {
            throw new ClassNotFoundException(name);
        }
        byte[] bytes;
        try (InputStream in = url.openStream()) {
            bytes = in.readAllBytes();
        } catch (IOException e) {
            throw new ClassNotFoundException(name, e);
        }
        byte[] defined = rewriter.rewrite(bytes, this);
        int dot = name.lastIndexOf('.');
        if (dot > 0) {
            String pkg = name.substring(0, dot);
            if (getDefinedPackage(pkg) == null) {
                try {
                    if (manifest != null) {
                        definePackage(pkg, manifest, jarUrl);
                    } else {
                        definePackage(pkg, null, null, null, null, null, null, null);
                    }
                } catch (IllegalArgumentException raced) {
                    // Another thread defined it first.
                }
            }
        }
        return defineClass(name, defined, 0, defined.length, new CodeSource(jarUrl, (CodeSigner[]) null));
    }

    /** Returns the loaders a plugin.yml plugin declared. */
    public List<MagnetitePluginClassLoader> dependencies() {
        return dependencies;
    }

    @Override
    protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
        return loadClass(name, resolve, true, true);
    }

    @Override
    public Class<?> loadClass(String name, boolean resolve, boolean checkGlobal, boolean checkLibraries)
            throws ClassNotFoundException {
        // This class speaks Minecraft classes.
        if (name.equals(STACK_CLASS) && !VanillaMode.ready()) {
            throw new ClassNotFoundException(name);
        }
        Class<?> made = name.startsWith(EntityClasses.PACKAGE) ? EntityClasses.find(name)
                : BlockDataClasses.find(name);
        if (made != null) {
            return made;
        }
        try {
            Class<?> result = super.loadClass(name, resolve);
            // Server classes found for another plugin are left to that plugin's own parent.
            if (checkGlobal || result.getClassLoader() == this) {
                return result;
            }
        } catch (ClassNotFoundException ignored) {
            // Try the libraries and other plugins.
        }
        URLClassLoader libs = libraries;
        if (checkLibraries && libs != null) {
            try {
                return libs.loadClass(name);
            } catch (ClassNotFoundException ignored) {
                // Try other plugins.
            }
        }
        if (checkGlobal) {
            Class<?> found = paper != null ? fromAccessible(name, resolve) : fromAny(name, resolve);
            if (found != null) {
                return found;
            }
        }
        throw new ClassNotFoundException(name);
    }

    // A lookup made on behalf of another plugin.
    private @Nullable Class<?> lookup(String name, boolean resolve) {
        try {
            return loadClass(name, resolve, false, true);
        } catch (ClassNotFoundException e) {
            return null;
        }
    }

    // Spigot rules.
    private @Nullable Class<?> fromAny(String name, boolean resolve) {
        for (MagnetitePluginClassLoader dependency : dependencies) {
            Class<?> found = dependency.lookup(name, resolve);
            if (found != null) {
                return found;
            }
        }
        for (MagnetitePluginClassLoader other : loaders.all()) {
            if (other == this || dependencies.contains(other) || !other.global()) {
                continue;
            }
            Class<?> found = other.lookup(name, resolve);
            if (found != null) {
                if (found.getClassLoader() == other && warnedUndeclared.add(other.description.getName())) {
                    logger.warning("Loaded class " + name + " from " + other.description.getFullName()
                            + " which is not a depend or softdepend of this plugin.");
                }
                return found;
            }
        }
        return null;
    }

    // Paper rules.
    private @Nullable Class<?> fromAccessible(String name, boolean resolve) {
        for (MagnetitePluginClassLoader other : accessible()) {
            Class<?> found = other.lookup(name, resolve);
            if (found != null) {
                return found;
            }
        }
        return null;
    }

    // Plugin.yml plugins and open Paper plugins make up the shared group.
    private boolean global() {
        return paper == null || paper.openClassloader();
    }

    private List<MagnetitePluginClassLoader> accessible() {
        int generation = loaders.generation();
        if (generation == accessGeneration) {
            return access;
        }
        synchronized (this) {
            List<MagnetitePluginClassLoader> out = new ArrayList<>();
            Set<MagnetitePluginClassLoader> seen = new HashSet<>();
            seen.add(this);
            Deque<String> pending = new ArrayDeque<>(paper == null ? List.of() : paper.classpathDependencies());
            Set<String> visited = new HashSet<>();
            while (!pending.isEmpty()) {
                String next = pending.poll().toLowerCase(Locale.ROOT);
                if (!visited.add(next)) {
                    continue;
                }
                MagnetitePluginClassLoader loader = loaders.byName(next);
                if (loader == null || !seen.add(loader)) {
                    continue;
                }
                out.add(loader);
                PaperPluginMeta meta = loader.paper;
                if (meta != null) {
                    pending.addAll(meta.classpathDependencies());
                } else {
                    pending.addAll(loader.description.getDepend());
                    pending.addAll(loader.description.getSoftDepend());
                }
            }
            if (paper != null && paper.openClassloader()) {
                for (MagnetitePluginClassLoader other : loaders.all()) {
                    if (other.global() && seen.add(other)) {
                        out.add(other);
                    }
                }
            }
            access = List.copyOf(out);
            accessGeneration = generation;
            return access;
        }
    }

    @Override
    public @Nullable URL getResource(String name) {
        return findResource(name);
    }

    @Override
    public Enumeration<URL> getResources(String name) throws IOException {
        return findResources(name);
    }

    @Override
    public PluginMeta getConfiguration() {
        return paper != null ? paper : description;
    }

    @Override
    public void init(JavaPlugin javaPlugin) {
        if (javaPlugin.getClass().getClassLoader() != this) {
            throw new IllegalArgumentException("Cannot initialize plugin outside of this class loader");
        }
        if (plugin != null) {
            throw new IllegalArgumentException("Plugin already initialized");
        }
        plugin = javaPlugin;
        javaPlugin.init(server, description, dataFolder, file, this, getConfiguration(), logger);
    }

    @Override
    public @Nullable JavaPlugin getPlugin() {
        return plugin;
    }

    @Override
    public @Nullable PluginClassLoaderGroup getGroup() {
        return null;
    }

    @Override
    public void close() throws IOException {
        try {
            URLClassLoader libs = libraries;
            if (libs != null) {
                libs.close();
            }
        } finally {
            super.close();
        }
    }

    @Override
    public String toString() {
        return "MagnetitePluginClassLoader{plugin=" + description.getFullName() + (paper != null ? ", paper" : "") + "}";
    }
}
