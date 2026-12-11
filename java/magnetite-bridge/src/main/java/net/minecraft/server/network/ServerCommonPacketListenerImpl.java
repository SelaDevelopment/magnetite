// Magnetite's own packet listener under the Minecraft name, ahead of Mojang's jar. Not Mojang code.
package net.minecraft.server.network;

import com.mojang.authlib.GameProfile;
import io.netty.channel.ChannelFutureListener;
import net.minecraft.network.Connection;
import net.minecraft.network.DisconnectionDetails;
import net.minecraft.network.PacketListener;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import org.jspecify.annotations.Nullable;

/** The packet listener parts every phase after login shares, the connection and sending. */
public abstract class ServerCommonPacketListenerImpl implements PacketListener {

    /** The connection of the player. Public like on Paper, plugins read it directly. */
    public final Connection connection;

    /** Creates the listener. */
    protected ServerCommonPacketListenerImpl(Connection connection) {
        this.connection = connection;
    }

    /** Sends a packet to the player. */
    public void send(Packet<?> packet) {
        connection.send(packet);
    }

    /** Sends a packet to the player. */
    public void send(Packet<?> packet, @Nullable ChannelFutureListener listener) {
        connection.send(packet);
    }

    /** Disconnects the player. */
    public abstract void disconnect(Component reason);

    /** Disconnects the player. */
    public void disconnect(DisconnectionDetails details) {
        disconnect(details.reason());
    }

    protected abstract GameProfile playerProfile();

    /** Returns the game profile of the connected player, never null. */
    public GameProfile getOwner() {
        return playerProfile();
    }

    /** Returns the ping of the player. */
    public abstract int latency();

    @Override
    public PacketFlow flow() {
        return PacketFlow.SERVERBOUND;
    }

    @Override
    public void onDisconnect(DisconnectionDetails details) {
        // Rust ends the connection.
    }
}
