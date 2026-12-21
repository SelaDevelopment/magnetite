package dev.magnetite.bridge.vanilla;

import com.mojang.authlib.GameProfile;
import io.netty.channel.ChannelFutureListener;
import net.minecraft.network.Connection;
import net.minecraft.network.ConnectionProtocol;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.common.ClientboundDisconnectPacket;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;

/** The packet listener of a player who has not joined. */
final class PendingListener extends ServerCommonPacketListenerImpl {

    private final GameProfile profile;

    PendingListener(Connection connection, GameProfile profile) {
        super(connection);
        this.profile = profile;
    }

    @Override
    public void disconnect(Component reason) {
        connection.send(new ClientboundDisconnectPacket(reason), ChannelFutureListener.CLOSE);
    }

    @Override
    protected GameProfile playerProfile() {
        return profile;
    }

    @Override
    public int latency() {
        return 0;
    }

    @Override
    public ConnectionProtocol protocol() {
        return ConnectionProtocol.CONFIGURATION;
    }

    @Override
    public boolean isAcceptingMessages() {
        return connection.isConnected();
    }
}
