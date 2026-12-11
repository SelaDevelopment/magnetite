package dev.magnetite.bridge.plugin;

import dev.magnetite.bridge.base.AbstractPluginLoader;
import java.util.Map;
import java.util.Set;
import org.bukkit.event.Event;
import org.bukkit.event.Listener;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.RegisteredListener;

/** Service behind JavaPlugin getPluginLoader. */
@SuppressWarnings("removal")
public final class LegacyPluginLoader extends AbstractPluginLoader {

    /** Creates the loader. Called by the service loader. */
    public LegacyPluginLoader() {
    }

    @Override
    public Map<Class<? extends Event>, Set<RegisteredListener>> createRegisteredListeners(Listener listener,
            Plugin plugin) {
        return MagnetitePluginManager.createRegisteredListeners(listener, plugin);
    }
}
