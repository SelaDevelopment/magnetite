package dev.magnetite.api.packet;

import java.nio.ByteBuffer;
import java.util.List;
import java.util.Optional;
import java.util.Set;
import net.kyori.adventure.key.Key;
import org.bukkit.entity.Player;
import org.bukkit.event.EventPriority;
import org.bukkit.plugin.Plugin;

/** Packet types, listeners and raw sends. Only frames of a type with a listener cross into Java. */
public interface PacketService {

    /** Looks up a packet type by name. */
    Optional<PacketType> type(ProtocolState state, PacketDirection direction, Key key);

    /** Lists all packet types of one state and direction. */
    List<PacketType> types(ProtocolState state, PacketDirection direction);

    /** Names a registry entry by the number packets carry for it. */
    Optional<Key> registryKey(Key registry, int id);

    /** Registers a listener for some packet types at normal priority. */
    default PacketRegistration register(Plugin plugin, Set<PacketType> types, PacketListener listener) {
        return register(plugin, types, EventPriority.NORMAL, listener);
    }

    /** Registers a listener for some packet types. MONITOR must not modify. */
    PacketRegistration register(
            Plugin plugin, Set<PacketType> types, EventPriority priority, PacketListener listener);

    /** Registers a listener for every packet of every connection. */
    PacketRegistration register(Plugin plugin, PacketListener listener);

    /** Sends a raw clientbound packet that skips packet listeners. */
    void send(Player player, PacketType type, ByteBuffer payload);
}
