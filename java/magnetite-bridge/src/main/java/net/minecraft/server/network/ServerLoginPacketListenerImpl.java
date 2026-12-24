// Magnetite's own login listener under the Minecraft name. Not Mojang code.
package net.minecraft.server.network;

import com.mojang.authlib.GameProfile;
import dev.magnetite.bridge.vanilla.LoginLink;
import dev.magnetite.bridge.vanilla.SessionCheck;
import io.netty.channel.ChannelFutureListener;
import java.security.MessageDigest;
import java.util.UUID;
import net.minecraft.network.Connection;
import net.minecraft.network.DisconnectionDetails;
import net.minecraft.network.TickablePacketListener;
import net.minecraft.network.chat.Component;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.cookie.ServerboundCookieResponsePacket;
import net.minecraft.network.protocol.login.ClientboundApplyOptionsPacket;
import net.minecraft.network.protocol.login.ClientboundLoginDisconnectPacket;
import net.minecraft.network.protocol.login.ConnectionOptionsPacket;
import net.minecraft.network.protocol.login.ServerLoginPacketListener;
import net.minecraft.network.protocol.login.ServerboundCustomQueryAnswerPacket;
import net.minecraft.network.protocol.login.ServerboundHelloPacket;
import net.minecraft.network.protocol.login.ServerboundKeyPacket;
import net.minecraft.network.protocol.login.ServerboundLoginAcknowledgedPacket;
import net.minecraft.network.protocol.login.ServerboundOptionsAppliedPacket;
import net.minecraft.server.MinecraftServer;
import net.minecraft.util.crypto.PublicPeerInfo;
import net.minecraft.util.crypto.SessionKeyExchange;
import net.minecraft.util.crypto.SessionKeys;
import net.minecraft.util.crypto.StreamCryptoUtils;
import org.bukkit.craftbukkit.util.CraftChatMessage;
import org.jspecify.annotations.Nullable;

/** Shows plugins the login of a player and lets them finish it. The Rust server runs every check. */
public class ServerLoginPacketListenerImpl implements ServerLoginPacketListener, TickablePacketListener {

    /** The connection that logs in. */
    public final Connection connection;
    /** How far the login is. */
    public volatile State state = State.HELLO;
    /** The name the client sent. */
    public @Nullable String requestedUsername;
    /** The id the client sent. */
    public @Nullable UUID requestedUuid;
    /** Who the player turned out to be. */
    public volatile @Nullable GameProfile resolvedUserProfile;
    /** Whether another server sent the player here. */
    public final boolean transferred;
    /** Lets names in that clients cannot type. */
    public boolean iKnowThisMayNotBeTheBestIdeaButPleaseDisableUsernameValidation;
    // Plugins set it when they ask the client for its key and leave the rest to the listener.
    private volatile @Nullable SessionKeyExchange sessionKeyExchange;
    private volatile @Nullable SessionKeys pendingSessionKeys;
    private volatile StreamCryptoUtils.@Nullable IVPair pendingIvSeeds;

    /** Creates the listener. */
    public ServerLoginPacketListenerImpl(@Nullable MinecraftServer server, Connection connection, boolean transferred) {
        this.connection = connection;
        this.transferred = transferred;
    }

    /** Finishes the login once a plugin set the state and the profile. */
    @Override
    public void tick() {
        GameProfile profile = resolvedUserProfile;
        if (state == State.VERIFYING && profile != null) {
            LoginLink.vouch(connection, profile);
        }
    }

    // Plugins call it through reflection.
    private void startOfflineClientVerification(GameProfile profile) {
        resolvedUserProfile = profile;
        state = State.VERIFYING;
        LoginLink.vouch(connection, profile);
    }

    // Asks the client to encrypt once its account is known.
    private void applyConnectionEncryption(GameProfile profile, SessionKeys keys) {
        resolvedUserProfile = profile;
        pendingSessionKeys = keys;
        state = State.APPLYING_ENCRYPTION;
        connection.send(new ClientboundApplyOptionsPacket(ConnectionOptionsPacket.FLAG_ENCRYPTION));
    }

    /** Tells whether the listener itself waits for a packet of this kind. */
    public boolean awaits(@Nullable Class<?> packet) {
        return packet == ServerboundKeyPacket.class && sessionKeyExchange != null
                || packet == ServerboundOptionsAppliedPacket.class && pendingSessionKeys != null;
    }

    // The Rust server calls the events once the login goes on.
    private GameProfile callPlayerPreLoginEvents(GameProfile profile) {
        return profile;
    }

    /** Returns the profile of a player without an account check. */
    protected GameProfile createOfflineProfile(String name) {
        return LoginLink.offlineProfile(connection, name);
    }

    /** Disconnects the player with a reason in the old color format. */
    public void disconnect(String reason) {
        disconnect(CraftChatMessage.fromStringOrEmpty(reason));
    }

    /** Disconnects the player. */
    public void disconnect(Component reason) {
        connection.send(new ClientboundLoginDisconnectPacket(reason), ChannelFutureListener.CLOSE);
    }

    /** Disconnects the player. */
    public void disconnectAsync(Component reason) {
        disconnect(reason);
    }

    /** Returns the name and the address for the log. */
    public String getUserName() {
        String address = connection.getLoggableAddress(true);
        return requestedUsername == null ? address : requestedUsername + " (" + address + ")";
    }

    @Override
    public void handleHello(ServerboundHelloPacket packet) {
        LoginLink.pass(connection, packet);
    }

    @Override
    public void handleKey(ServerboundKeyPacket packet) {
        SessionKeyExchange exchange = sessionKeyExchange;
        if (exchange == null) {
            LoginLink.pass(connection, packet);
            return;
        }
        sessionKeyExchange = null;
        String name = requestedUsername;
        if (state != State.KEY || name == null) {
            throw new IllegalStateException("Unexpected key packet");
        }
        SessionKeys keys = exchange.createSessionKeys(new PublicPeerInfo(packet.clientKey(), name));
        byte[] signature = keys.computeIntegrityDigest();
        if (!MessageDigest.isEqual(signature, packet.signature())) {
            throw new IllegalStateException("Protocol error");
        }
        pendingIvSeeds = new StreamCryptoUtils.IVGenerator(signature).generatePair();
        state = State.AUTHENTICATING;
        SessionCheck.start(name, keys.computeKeysAuthenticationDigest(), connection.getRemoteAddress(),
                profile -> applyConnectionEncryption(profile, keys), this::disconnect);
    }

    @Override
    public void handleCustomQueryPacket(ServerboundCustomQueryAnswerPacket packet) {
        LoginLink.pass(connection, packet);
    }

    @Override
    public void handleOptionsEnabled(ServerboundOptionsAppliedPacket packet) {
        SessionKeys keys = pendingSessionKeys;
        StreamCryptoUtils.IVPair starts = pendingIvSeeds;
        GameProfile profile = resolvedUserProfile;
        if (keys == null) {
            LoginLink.pass(connection, packet);
            return;
        }
        pendingSessionKeys = null;
        if (state != State.APPLYING_ENCRYPTION || starts == null || profile == null) {
            throw new IllegalStateException("Unexpected acknowledgement packet");
        }
        connection.setEncryptionKey(keys.inboundStreamKey(SessionKeyExchange.DEFAULT_SERVER_SIDE),
                starts.clientToServer(), keys.outboundStreamKey(SessionKeyExchange.DEFAULT_SERVER_SIDE),
                starts.serverToClient());
        startOfflineClientVerification(profile);
    }

    @Override
    public void handleLoginAcknowledgement(ServerboundLoginAcknowledgedPacket packet) {
        LoginLink.pass(connection, packet);
    }

    @Override
    public void handleCookieResponse(ServerboundCookieResponsePacket packet) {
        LoginLink.pass(connection, packet);
    }

    @Override
    public PacketFlow flow() {
        return PacketFlow.SERVERBOUND;
    }

    @Override
    public void onDisconnect(DisconnectionDetails details) {
        // Rust ends the connection.
    }

    @Override
    public boolean isAcceptingMessages() {
        return connection.isConnected();
    }

    /** The steps of a login. */
    public enum State {
        /** The client has not said who it is. */
        HELLO,
        /** The client was asked for its key. */
        KEY,
        /** The account check runs. */
        AUTHENTICATING,
        /** The client was asked to encrypt. */
        APPLYING_ENCRYPTION,
        /** Unused. */
        NEGOTIATING,
        /** The checks of the server run. */
        VERIFYING,
        /** Unused. */
        WAITING_FOR_DUPE_DISCONNECT,
        /** The client was told that the login is done. */
        PROTOCOL_SWITCHING,
        /** The configuration starts. */
        ACCEPTED
    }
}
