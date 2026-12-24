// Magnetite's own connection class under the Minecraft name. Not Mojang code.
package net.minecraft.network;

import com.mojang.authlib.properties.Property;
import dev.magnetite.bridge.net.ConnectionHandler;
import dev.magnetite.bridge.net.PlayerChannel;
import dev.magnetite.bridge.net.StreamKey;
import dev.magnetite.bridge.vanilla.PacketSender;
import io.netty.channel.Channel;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelId;
import java.net.SocketAddress;
import java.util.UUID;
import javax.crypto.Cipher;
import javax.crypto.SecretKey;
import javax.crypto.spec.IvParameterSpec;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import org.jspecify.annotations.Nullable;

/** One client connection. */
public class Connection extends ConnectionHandler {

    /** The Netty channel. Plugins may swap it. */
    public volatile @Nullable Channel channel;
    /** The client address. The server uses the one plugins set before the login. */
    public volatile @Nullable SocketAddress address;
    /** The id a plugin gives the player of a server without account checks. */
    public volatile @Nullable UUID spoofedUUID;
    /** The properties a plugin gives the player of a server without account checks. */
    public volatile Property @Nullable [] spoofedProfile;
    private volatile @Nullable PacketListener packetListener;

    /** Creates a connection. */
    public Connection(@Nullable Channel channel) {
        this.channel = channel;
        this.address = channel == null ? null : channel.remoteAddress();
    }

    @Override
    public void channelActive(ChannelHandlerContext ctx) throws Exception {
        Channel active = ctx.channel();
        channel = active;
        address = active.remoteAddress();
        super.channelActive(ctx);
    }

    /** Handles a packet of the client. Plugins call it through reflection. */
    protected void channelRead0(@Nullable ChannelHandlerContext ctx, Packet<?> packet) {
        receive(packet);
    }

    /** Sends a packet to the client. */
    public void send(Packet<?> packet) {
        send(packet, null);
    }

    /** Sends a packet to the client. The listener is only called before the join. */
    public void send(Packet<?> packet, @Nullable ChannelFutureListener listener) {
        Channel c = channel;
        if (packetListener instanceof ServerGamePacketListenerImpl game) {
            PacketSender.send(game.player, packet);
        } else if (c != null) {
            ChannelFuture sent = c.writeAndFlush(packet);
            if (listener != null) {
                sent.addListener(listener);
            }
        }
    }

    /** Sends a packet to the client. */
    public void send(Packet<?> packet, @Nullable ChannelFutureListener listener, boolean flush) {
        send(packet, listener);
    }

    /** Returns the client address. */
    public @Nullable SocketAddress getRemoteAddress() {
        SocketAddress known = address;
        if (known == null && packetListener instanceof ServerGamePacketListenerImpl game) {
            known = game.player.getBukkitEntity().getAddress();
        }
        return known;
    }

    /** Tells whether the connection is open. */
    public boolean isConnected() {
        Channel c = channel;
        return c == null ? packetListener instanceof ServerGamePacketListenerImpl game
                && game.player.getBukkitEntity().isOnline() : c.isOpen();
    }

    /** Disconnects the client with a reason. */
    public void disconnect(Component reason) {
        if (packetListener instanceof ServerCommonPacketListenerImpl listener) {
            listener.disconnect(reason);
        } else if (packetListener instanceof ServerLoginPacketListenerImpl login) {
            login.disconnect(reason);
        }
    }

    /** Returns the direction packets arrive from. */
    public PacketFlow getReceiving() {
        return PacketFlow.SERVERBOUND;
    }

    /** Returns the direction packets leave in. */
    public PacketFlow getSending() {
        return PacketFlow.CLIENTBOUND;
    }

    /** Returns what handles the packets of this connection. */
    public @Nullable PacketListener getPacketListener() {
        return packetListener;
    }

    /** Sets what handles the packets of this connection. */
    public void setListener(PacketListener listener) {
        packetListener = listener;
    }

    /** Sets what handles the packets of this connection. The decoder follows the packets by itself. */
    public <T extends PacketListener> void setupInboundProtocol(ProtocolInfo<T> protocol, T listener) {
        setListener(listener);
    }

    /** Does nothing. The encoder follows the packets by itself. */
    public void setupOutboundProtocol(ProtocolInfo<?> protocol) {
        // The session of the channel knows the protocol.
    }

    /** Returns the id of the channel. */
    public @Nullable ChannelId channelId() {
        Channel c = channel;
        return c == null ? null : c.id();
    }

    /** Encrypts both directions from here on. */
    public void setEncryptionKey(SecretKey fromClient, IvParameterSpec fromClientStart, SecretKey forClient,
            IvParameterSpec forClientStart) {
        encrypt(StreamKey.of(false, fromClient, fromClientStart), StreamKey.of(true, forClient, forClientStart));
    }

    /** Encrypts both directions from here on. */
    public void setEncryptionKey(Cipher decrypt, Cipher encrypt) {
        encrypt(StreamKey.of(false, decrypt), StreamKey.of(true, encrypt));
    }

    /** Decrypts what the client sends from here on. */
    public void setInboundEncryptionKey(Cipher decrypt) {
        encrypt(StreamKey.of(false, decrypt));
    }

    /** Encrypts what the client gets from here on. */
    public void setOutboundEncryptionKey(Cipher encrypt) {
        encrypt(StreamKey.of(true, encrypt));
    }

    /** Encrypts both directions with one key the way older clients do. */
    public void setupEncryption(SecretKey key) {
        IvParameterSpec start = new IvParameterSpec(key.getEncoded());
        setEncryptionKey(key, start, key, start);
    }

    private void encrypt(StreamKey key) {
        home().encrypt(key);
    }

    private void encrypt(StreamKey fromClient, StreamKey forClient) {
        PlayerChannel home = home();
        if (!home.isEncrypted()) {
            home.encrypt(fromClient);
            home.encrypt(forClient);
        }
    }

    private PlayerChannel home() {
        PlayerChannel home = playerChannel();
        if (home == null) {
            throw new IllegalStateException("The connection is not open");
        }
        return home;
    }

    /** Returns the client address for the log. */
    public String getLoggableAddress(boolean logged) {
        SocketAddress known = getRemoteAddress();
        if (known == null) {
            return "local";
        }
        return logged ? known.toString() : "IP hidden";
    }

    /** Disconnects the client. */
    public void disconnect(DisconnectionDetails details) {
        disconnect(details.reason());
    }

    /** Returns the player once it joined. */
    public @Nullable ServerPlayer getPlayer() {
        return packetListener instanceof ServerGamePacketListenerImpl game ? game.player : null;
    }

    /** Tells whether the client runs in the same program. */
    public boolean isMemoryConnection() {
        return false;
    }

    /** Tells whether the connection still opens. */
    public boolean isConnecting() {
        return channel == null && packetListener == null;
    }

    /** Sends what waits in the channel. */
    public void flushChannel() {
        Channel c = channel;
        if (c != null) {
            c.flush();
        }
    }
}
