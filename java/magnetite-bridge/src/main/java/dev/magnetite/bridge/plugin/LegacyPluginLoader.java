package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.base.AbstractPluginLoader;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.util.Map;
import java.util.Set;
import java.util.jar.JarEntry;
import java.util.jar.JarFile;
import java.util.regex.Pattern;
import org.bukkit.Bukkit;
import org.bukkit.event.Event;
import org.bukkit.event.Listener;
import org.bukkit.plugin.InvalidDescriptionException;
import org.bukkit.plugin.InvalidPluginException;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.PluginDescriptionFile;
import org.bukkit.plugin.RegisteredListener;

/** Service behind JavaPlugin getPluginLoader, which hands every call to the plugin manager. */
@SuppressWarnings("removal")
public final class LegacyPluginLoader extends AbstractPluginLoader {

    private static final Pattern[] NO_FILTERS = new Pattern[0];

    /** Creates the loader. Called by the service loader. */
    public LegacyPluginLoader() {
    }

    @Override
    public Map<Class<? extends Event>, Set<RegisteredListener>> createRegisteredListeners(Listener listener,
            Plugin plugin) {
        return MagnetitePluginManager.createRegisteredListeners(listener, plugin);
    }

    @Override
    public Plugin loadPlugin(File file) throws InvalidPluginException {
        try {
            Plugin plugin = Bukkit.getPluginManager().loadPlugin(file);
            if (plugin == null) {
                throw new InvalidPluginException("Could not load " + file);
            }
            return plugin;
        } catch (InvalidDescriptionException e) {
            throw new InvalidPluginException(e);
        }
    }

    @Override
    public PluginDescriptionFile getPluginDescription(File file) throws InvalidDescriptionException {
        try (JarFile jar = new JarFile(file)) {
            if (jar.getJarEntry("paper-plugin.yml") != null) {
                throw new InvalidDescriptionException(
                        "Plugin type does not use plugin.yml. Cannot read file description.");
            }
            JarEntry entry = jar.getJarEntry("plugin.yml");
            if (entry == null) {
                throw new InvalidDescriptionException(new FileNotFoundException("Jar does not contain plugin.yml"));
            }
            try (InputStream in = jar.getInputStream(entry)) {
                return new PluginDescriptionFile(in);
            }
        } catch (InvalidDescriptionException e) {
            throw e;
        } catch (IOException e) {
            throw new InvalidDescriptionException(e);
        }
    }

    @Override
    public Pattern[] getPluginFileFilters() {
        return NO_FILTERS;
    }

    @Override
    public void enablePlugin(Plugin plugin) {
        Bukkit.getPluginManager().enablePlugin(plugin);
    }

    @Override
    public void disablePlugin(Plugin plugin) {
        Bukkit.getPluginManager().disablePlugin(plugin);
    }
}
