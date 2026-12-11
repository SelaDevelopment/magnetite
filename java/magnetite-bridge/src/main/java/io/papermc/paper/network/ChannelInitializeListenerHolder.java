package io.papermc.paper.network;

import io.netty.channel.Channel;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.kyori.adventure.key.Key;
import org.jspecify.annotations.Nullable;

/** The channel initialize listeners of all plugins, keyed by the plugin chosen key. */
public final class ChannelInitializeListenerHolder {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final Object LOCK = new Object();
    private static volatile Map<Key, ChannelInitializeListener> listeners = Map.of();

    private ChannelInitializeListenerHolder() {
    }

    /** Tells whether a listener with this key exists. */
    public static boolean hasListener(Key key) {
        return listeners.containsKey(key);
    }

    /** Tells whether any listener exists. */
    public static boolean hasListeners() {
        return !listeners.isEmpty();
    }

    /** Returns a read only view of the listeners. */
    public static Map<Key, ChannelInitializeListener> getListeners() {
        return listeners;
    }

    /** Adds or replaces a listener. */
    public static void addListener(Key key, ChannelInitializeListener listener) {
        synchronized (LOCK) {
            Map<Key, ChannelInitializeListener> next = new LinkedHashMap<>(listeners);
            next.put(key, listener);
            listeners = Collections.unmodifiableMap(next);
        }
    }

    /** Removes a listener by key and returns it, null when none was registered. */
    public static @Nullable ChannelInitializeListener removeListener(Key key) {
        synchronized (LOCK) {
            Map<Key, ChannelInitializeListener> next = new LinkedHashMap<>(listeners);
            ChannelInitializeListener removed = next.remove(key);
            listeners = Collections.unmodifiableMap(next);
            return removed;
        }
    }

    /** Runs every listener for a new connection. A failing listener is logged and skipped. */
    public static void callListeners(Channel channel) {
        for (Map.Entry<Key, ChannelInitializeListener> entry : listeners.entrySet()) {
            try {
                entry.getValue().afterInitChannel(channel);
            } catch (RuntimeException | LinkageError e) {
                // The listener object may be a proxy, so only its key is printed.
                LOGGER.log(Level.WARNING, "Channel initialize listener " + entry.getKey().asString() + " failed", e);
            }
        }
    }
}
