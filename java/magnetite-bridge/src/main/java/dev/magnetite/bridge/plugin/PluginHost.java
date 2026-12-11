package dev.magnetite.bridge.plugin;

import org.bukkit.Server;
import org.bukkit.plugin.Plugin;

/** Server services the plugin manager depends on. */
public interface PluginHost {

    /** Returns the Bukkit server. */
    Server server();

    /** Tells whether the server is shutting down. */
    boolean isStopping();

    /** Drops everything a disabled plugin still holds, such as tasks, services and channels. */
    void releasePlugin(Plugin plugin);

    /** Called after the Paper bootstrappers ran, before any plugin is created. */
    void afterBootstrap();
}
