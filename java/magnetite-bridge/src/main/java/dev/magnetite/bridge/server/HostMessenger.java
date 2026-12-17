package dev.magnetite.bridge.server;

import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.messaging.PluginMessageListener;
import org.bukkit.plugin.messaging.PluginMessageListenerRegistration;
import org.bukkit.plugin.messaging.StandardMessenger;

/** The plugin channels. Rust hears which ones plugins listen on. */
final class HostMessenger extends StandardMessenger {

    private final Object lock = new Object();
    private String told = "";

    @Override
    public PluginMessageListenerRegistration registerIncomingPluginChannel(Plugin plugin, String channel,
            PluginMessageListener listener) {
        PluginMessageListenerRegistration made = super.registerIncomingPluginChannel(plugin, channel, listener);
        tell();
        return made;
    }

    @Override
    public void unregisterIncomingPluginChannel(Plugin plugin, String channel, PluginMessageListener listener) {
        super.unregisterIncomingPluginChannel(plugin, channel, listener);
        tell();
    }

    @Override
    public void unregisterIncomingPluginChannel(Plugin plugin, String channel) {
        super.unregisterIncomingPluginChannel(plugin, channel);
        tell();
    }

    @Override
    public void unregisterIncomingPluginChannel(Plugin plugin) {
        super.unregisterIncomingPluginChannel(plugin);
        tell();
    }

    private void tell() {
        synchronized (lock) {
            String now = String.join("\0", getIncomingChannels());
            if (!now.equals(told)) {
                told = now;
                ServerHooks.announceChannels(now);
            }
        }
    }
}
