package dev.magnetite.bridge.plugin;

import java.lang.reflect.Field;
import java.util.List;
import java.util.Map;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.SimplePluginManager;

/** The plugin lists that other plugins edit through reflection. */
@SuppressWarnings("removal")
final class PluginLists {

    private final List<Plugin> plugins;
    private final Map<String, Plugin> names;

    @SuppressWarnings("unchecked")
    PluginLists(SimplePluginManager front) {
        this.plugins = (List<Plugin>) read(front, "plugins");
        this.names = (Map<String, Plugin>) read(front, "lookupNames");
    }

    private static Object read(SimplePluginManager front, String name) {
        try {
            Field field = SimplePluginManager.class.getDeclaredField(name);
            field.setAccessible(true);
            return field.get(front);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException("The API has no plugin list " + name, e);
        }
    }

    /** Lists a loaded plugin. */
    void add(Plugin plugin) {
        synchronized (plugins) {
            plugins.add(plugin);
            names.put(plugin.getName(), plugin);
        }
    }

    /** Returns how many plugins are listed. */
    int size() {
        return plugins.size();
    }

    /** Tells whether nobody took the plugin off the list. */
    boolean holds(Plugin plugin) {
        synchronized (plugins) {
            return plugins.contains(plugin);
        }
    }

    /** Takes a plugin off the list. */
    void remove(Plugin plugin) {
        synchronized (plugins) {
            plugins.remove(plugin);
            names.values().removeIf(p -> p == plugin);
        }
    }

    /** Empties the lists. */
    void clear() {
        synchronized (plugins) {
            plugins.clear();
            names.clear();
        }
    }
}
