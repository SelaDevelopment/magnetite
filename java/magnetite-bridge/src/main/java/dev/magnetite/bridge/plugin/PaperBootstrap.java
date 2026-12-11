package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.lifecycle.LifecycleManager;
import io.papermc.paper.plugin.bootstrap.BootstrapContext;
import io.papermc.paper.plugin.bootstrap.PluginBootstrap;
import io.papermc.paper.plugin.bootstrap.PluginProviderContext;
import io.papermc.paper.plugin.configuration.PluginMeta;
import io.papermc.paper.plugin.lifecycle.event.LifecycleEventManager;
import io.papermc.paper.plugin.loader.PluginClasspathBuilder;
import io.papermc.paper.plugin.loader.PluginLoader;
import io.papermc.paper.plugin.loader.library.ClassPathLibrary;
import java.io.File;
import java.lang.reflect.Constructor;
import java.lang.reflect.InvocationTargetException;
import java.net.MalformedURLException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.kyori.adventure.text.logger.slf4j.ComponentLogger;
import org.bukkit.plugin.java.JavaPlugin;
import org.jspecify.annotations.Nullable;

/** The Paper entry points of one paper-plugin.yml plugin. */
final class PaperBootstrap implements BootstrapContext {

    private final PaperPluginMeta meta;
    private final File file;
    private final File dataFolder;
    private final ComponentLogger logger;
    private final LifecycleManager<BootstrapContext> lifecycle;
    private volatile boolean open = true;
    private @Nullable PluginBootstrap bootstrapper;

    PaperBootstrap(PaperPluginMeta meta, File file, File dataFolder) {
        this.meta = meta;
        this.file = file;
        this.dataFolder = dataFolder;
        this.logger = ComponentLogger.logger(meta.getLoggerPrefix() != null ? meta.getLoggerPrefix() : meta.getName());
        this.lifecycle = new LifecycleManager<>(this, () -> open);
    }

    /** Runs the plugin loader, which lists the class path libraries. */
    List<URL> classpath(ClassLoader server) throws Exception {
        String name = meta.loader();
        List<URL> out = new ArrayList<>();
        if (name == null) {
            return out;
        }
        List<Path> paths = new ArrayList<>();
        // The loader runs before the libraries exist, so it gets a loader over the jar alone.
        try (URLClassLoader simple = new URLClassLoader(meta.getName() + " loader",
                new URL[] {file.toURI().toURL()}, server)) {
            PluginLoader loader = create(name, PluginLoader.class, simple);
            List<ClassPathLibrary> libraries = new ArrayList<>();
            loader.classloader(new PluginClasspathBuilder() {
                @Override
                public PluginClasspathBuilder addLibrary(ClassPathLibrary library) {
                    libraries.add(library);
                    return this;
                }

                @Override
                public PluginProviderContext getContext() {
                    return PaperBootstrap.this;
                }
            });
            for (ClassPathLibrary library : libraries) {
                library.register(paths::add);
            }
        }
        for (Path path : paths) {
            try {
                out.add(path.toUri().toURL());
            } catch (MalformedURLException e) {
                throw new IllegalArgumentException("Bad library path " + path, e);
            }
        }
        return out;
    }

    /** Creates and runs the bootstrapper in the plugin class loader. */
    void bootstrap(ClassLoader loader) throws Exception {
        try {
            String name = meta.bootstrapper();
            if (name != null) {
                PluginBootstrap created = create(name, PluginBootstrap.class, loader);
                bootstrapper = created;
                created.bootstrap(this);
            }
        } finally {
            open = false;
        }
    }

    /** Creates the plugin through the bootstrapper, or from the main class when there is none. */
    JavaPlugin createPlugin(ClassLoader loader) throws Exception {
        PluginBootstrap created = bootstrapper;
        if (created != null) {
            return created.createPlugin(this);
        }
        return create(meta.getMainClass(), JavaPlugin.class, loader);
    }

    // Paper ProviderUtil, any declared no argument constructor works.
    private static <T> T create(String name, Class<T> type, ClassLoader loader) throws Exception {
        Class<?> found = Class.forName(name, true, loader);
        if (!type.isAssignableFrom(found)) {
            throw new ClassCastException("class '" + name + "' does not extend '" + type.getName() + "'");
        }
        Constructor<? extends T> constructor = found.asSubclass(type).getDeclaredConstructor();
        constructor.setAccessible(true);
        try {
            return constructor.newInstance();
        } catch (InvocationTargetException e) {
            Throwable cause = e.getCause();
            if (cause instanceof Exception ex) {
                throw ex;
            }
            if (cause instanceof Error err) {
                throw err;
            }
            throw e;
        }
    }

    @Override
    public PluginMeta getConfiguration() {
        return meta;
    }

    @Override
    public Path getDataDirectory() {
        return dataFolder.toPath();
    }

    @Override
    public ComponentLogger getLogger() {
        return logger;
    }

    @Override
    public Path getPluginSource() {
        return file.toPath();
    }

    @Override
    public PluginMeta getPluginMeta() {
        return meta;
    }

    @Override
    public LifecycleEventManager<BootstrapContext> getLifecycleManager() {
        return lifecycle;
    }

    @Override
    public String toString() {
        return "BootstrapContext{" + meta.getDisplayName() + "}";
    }
}
