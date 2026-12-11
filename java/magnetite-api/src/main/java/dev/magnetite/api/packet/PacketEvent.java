package dev.magnetite.api.packet;

import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** One packet passing through the listener chain. Valid only during the listener call. */
public interface PacketEvent {

    /** Returns the packet type, which a replace with a new type changes. */
    PacketType type();

    /** Returns the direction of the current type. */
    default PacketDirection direction() {
        return type().direction();
    }

    /** Returns the player of this connection, or null before the play state. */
    @Nullable Player player();

    /** Returns the remote address of the connection. */
    InetSocketAddress address();

    /** Returns a connection id, unique on this server and stable for the connection lifetime. */
    long connectionId();

    /** Returns the decrypted, decompressed packet body after the id VarInt, read only. */
    ByteBuffer payload();

    /** Tells whether a listener cancelled this packet, so it will be dropped. */
    boolean isCancelled();

    /** Sets whether this packet is dropped. Later listeners still see it. */
    void setCancelled(boolean cancelled);

    /** Drops this packet. */
    default void cancel() {
        setCancelled(true);
    }

    /** Replaces the body and keeps the type. The remaining bytes are copied now. */
    void replace(ByteBuffer payload);

    /** Replaces type and body, throwing IllegalArgumentException if state or direction differ. */
    void replace(PacketType type, ByteBuffer payload);

    /** Tells whether a listener replaced this packet. */
    boolean isReplaced();
}
