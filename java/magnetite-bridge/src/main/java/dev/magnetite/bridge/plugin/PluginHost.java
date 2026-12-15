package dev.magnetite.bridge.plugin;

import org.bukkit.Server;
import org.bukkit.plugin.Plugin;

/** Server services the plugin manager depends on. */
public interface PluginHost {

    /** Returns the Bukkit server. */
    Server server();

    /** Tells whether the server is shutting down. */
    boolean isStopping();

    /** Drops everything a disabled plugin still holds. */
    void releasePlugin(Plugin plugin);

    /** Called after the Paper bootstrappers ran. */
    void afterBootstrap();
}
