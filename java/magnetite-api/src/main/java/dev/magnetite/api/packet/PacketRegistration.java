package dev.magnetite.api.packet;

import java.util.Set;
import org.bukkit.event.EventPriority;
import org.bukkit.plugin.Plugin;

/** A registered packet listener. Removed automatically when its plugin disables. */
public interface PacketRegistration {

    /** Returns the plugin whose disable removes this listener. */
    Plugin plugin();

    /** Returns the filtered packet types, empty for an all packets listener. */
    Set<PacketType> types();

    /** Tells whether this listener receives every packet of every connection. */
    boolean allPackets();

    /** Returns the listener priority. Lower priorities run first. */
    EventPriority priority();

    /** Tells whether the listener is still registered, false after unregister or plugin disable. */
    boolean isActive();

    /** Removes the listener. Safe to call twice. */
    void unregister();
}
