package dev.magnetite.bridge.vanilla;

import com.google.common.collect.ImmutableMultimap;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.properties.Property;
import com.mojang.authlib.properties.PropertyMap;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.net.PlayerChannel;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.net.InetSocketAddress;
import java.util.Objects;
import java.util.UUID;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.core.UUIDUtil;
import net.minecraft.network.Connection;
import net.minecraft.network.TickablePacketListener;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.login.ClientboundApplyOptionsPacket;
import net.minecraft.network.protocol.login.ClientboundKeyPacket;
import net.minecraft.network.protocol.login.ClientboundLoginFinishedPacket;
import net.minecraft.network.protocol.login.ServerLoginPacketListener;
import net.minecraft.network.protocol.login.ServerboundHelloPacket;
import net.minecraft.network.protocol.login.ServerboundKeyPacket;
import net.minecraft.network.protocol.login.ServerboundLoginAcknowledgedPacket;
import net.minecraft.network.protocol.login.ServerboundOptionsAppliedPacket;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import net.minecraft.server.network.ServerLoginPacketListenerImpl.State;
import org.jspecify.annotations.Nullable;

/** Tells the Rust server what plugins decide about a login. */
public final class LoginLink {

    // Rust reads the same bits.
    private static final int VOUCHED = 1;
    private static final int ANY_NAME = 2;
    private static final long TICK_MILLIS = 50;
    private static final byte[] NOBODY = new byte[0];
    private static final Logger LOGGER = Logger.getLogger("Magnetite");

    private final Connection connection;
    private final PlayerChannel channel;
    // The server knows who logs in.
    private volatile boolean known;
    private boolean greeted;
    private boolean passing;

    /** Gives a connection its login listener. */
    LoginLink(Connection connection, PlayerChannel channel, boolean transferred) {
        this.connection = connection;
        this.channel = channel;
        connection.setListener(new ServerLoginPacketListenerImpl(null, connection, transferred));
    }

    private static @Nullable LoginLink of(Connection connection) {
        PlayerChannel channel = connection.playerChannel();
        return channel != null && channel.session() instanceof VanillaLayer.Session session ? session.login() : null;
    }

    /** Lets a player in without an account check. Only plugins call it. */
    public static void vouch(Connection connection, GameProfile profile) {
        LoginLink link = of(connection);
        if (link == null || link.known) {
            return;
        }
        byte[] player = bytes(profile);
        link.onLoop(() -> {
            if (!link.known) {
                link.known = true;
                link.channel.login(VOUCHED, link.moved(), player);
            }
        });
    }

    /** Hands the server a login packet past the listener. */
    public static void pass(Connection connection, Packet<?> packet) {
        LoginLink link = of(connection);
        if (link != null) {
            link.onLoop(() -> {
                link.passing = true;
                try {
                    link.channel.toServer(packet);
                } finally {
                    link.passing = false;
                }
            });
        }
    }

    /** Returns the profile of a player without an account check. */
    public static GameProfile offlineProfile(Connection connection, String name) {
        UUID id = connection.spoofedUUID;
        ImmutableMultimap.Builder<String, Property> properties = ImmutableMultimap.builder();
        Property[] given = connection.spoofedProfile;
        if (given != null) {
            for (Property property : given) {
                properties.put(property.name(), property);
            }
        }
        return new GameProfile(id == null ? UUIDUtil.createOfflinePlayerUUID(name) : id, name,
                new PropertyMap(properties.build()));
    }

    /** Gives a packet to the listener when it is one of a plugin or waits for it. */
    boolean diverts(Object msg, @Nullable Class<?> type) {
        if (passing || !(connection.getPacketListener() instanceof ServerLoginPacketListener listener)
                || listener.getClass() == ServerLoginPacketListenerImpl.class
                && !((ServerLoginPacketListenerImpl) listener).awaits(type)) {
            return false;
        }
        Packet<?> packet = switch (msg) {
            case RawPacket raw -> decode(Protocols.SERVERBOUND, Unpooled.wrappedBuffer(raw.frame()));
            case ByteBuf frame -> decode(Protocols.SERVERBOUND, frame);
            default -> (Packet<?>) msg;
        };
        handle(packet, listener);
        return true;
    }

    @SuppressWarnings("unchecked")
    private static void handle(Packet<?> packet, ServerLoginPacketListener listener) {
        ((Packet<ServerLoginPacketListener>) packet).handle(listener);
    }

    /** Watches a login packet that enters the pipeline. */
    void arrives(@Nullable Class<?> type) {
        if (type == ServerboundHelloPacket.class) {
            // Another one could get past a plugin that already deals with the first.
            if (greeted) {
                throw new IllegalStateException("Unexpected hello packet");
            }
            greeted = true;
            tickLater();
        }
    }

    /** Follows a login packet for the server. */
    void toServer(@Nullable Class<?> type, ByteBuf frame) {
        if (type == ServerboundHelloPacket.class) {
            if (!known) {
                known = true;
                greet(frame);
            }
        } else if (type == ServerboundKeyPacket.class) {
            reach(State.AUTHENTICATING);
        } else if (type == ServerboundOptionsAppliedPacket.class) {
            reach(State.VERIFYING);
        } else if (type == ServerboundLoginAcknowledgedPacket.class) {
            reach(State.ACCEPTED);
        }
    }

    /** Follows a login packet for the client. */
    void toClient(@Nullable Class<?> type, ByteBuf frame) {
        // Until then only plugins send something.
        if (!known) {
            return;
        }
        if (type == ClientboundKeyPacket.class) {
            reach(State.KEY);
        } else if (type == ClientboundApplyOptionsPacket.class) {
            reach(State.APPLYING_ENCRYPTION);
        } else if (type == ClientboundLoginFinishedPacket.class) {
            if (decode(Protocols.CLIENTBOUND, frame) instanceof ClientboundLoginFinishedPacket done
                    && listener() instanceof ServerLoginPacketListenerImpl listener) {
                listener.resolvedUserProfile = done.gameProfile();
            }
            reach(State.PROTOCOL_SWITCHING);
        }
    }

    // Tells Rust about the changes of plugins before the first packet of the client.
    private void greet(ByteBuf frame) {
        ServerboundHelloPacket hello;
        try {
            hello = (ServerboundHelloPacket) decode(Protocols.SERVERBOUND, frame);
        } catch (RuntimeException e) {
            // Rust refuses the packet.
            return;
        }
        int flags = 0;
        ServerLoginPacketListenerImpl listener = listener();
        if (listener != null) {
            listener.requestedUsername = hello.name();
            listener.requestedUuid = hello.profileId();
            flags = listener.iKnowThisMayNotBeTheBestIdeaButPleaseDisableUsernameValidation ? ANY_NAME : 0;
        }
        boolean spoofed = connection.spoofedUUID != null || connection.spoofedProfile != null;
        InetSocketAddress moved = moved();
        if (flags != 0 || spoofed || moved != null) {
            channel.login(flags, moved, spoofed ? bytes(offlineProfile(connection, hello.name())) : NOBODY);
        }
    }

    private @Nullable ServerLoginPacketListenerImpl listener() {
        return connection.getPacketListener() instanceof ServerLoginPacketListenerImpl listener ? listener : null;
    }

    private void reach(State state) {
        ServerLoginPacketListenerImpl listener = listener();
        if (listener != null) {
            listener.state = state;
        }
    }

    // The address a plugin gave the player.
    private @Nullable InetSocketAddress moved() {
        return connection.address instanceof InetSocketAddress now && !now.isUnresolved()
                && !now.equals(channel.remoteAddress()) ? now : null;
    }

    private void tickLater() {
        try {
            channel.eventLoop().schedule(this::tick, TICK_MILLIS, TimeUnit.MILLISECONDS);
        } catch (RejectedExecutionException e) {
            // The event loops stopped with the server.
        }
    }

    // Ticks the listener as long as a plugin keeps the login to itself.
    private void tick() {
        if (known || !channel.isOpen()) {
            return;
        }
        ServerThread.later(() -> {
            try {
                if (!known && connection.getPacketListener() instanceof TickablePacketListener listener) {
                    listener.tick();
                }
            } catch (RuntimeException | LinkageError e) {
                channel.pipeline().fireExceptionCaught(e);
            }
            tickLater();
        });
    }

    private void onLoop(Runnable task) {
        if (channel.eventLoop().inEventLoop()) {
            task.run();
        } else {
            channel.eventLoop().execute(() -> {
                try {
                    task.run();
                } catch (RuntimeException e) {
                    channel.pipeline().fireExceptionCaught(e);
                }
            });
        }
    }

    private static Packet<?> decode(int direction, ByteBuf frame) {
        Protocols.Table table = VanillaRuntime.protocols().table(Protocols.LOGIN, direction);
        return Objects.requireNonNull(table.codec).decode(frame.slice());
    }

    // The network form of a profile. Rust refuses the empty one.
    private static byte[] bytes(GameProfile profile) {
        ByteBuf out = Unpooled.buffer();
        try {
            ByteBufCodecs.GAME_PROFILE.encode(out, profile);
            return ByteBufUtil.getBytes(out);
        } catch (RuntimeException e) {
            LOGGER.log(Level.WARNING, "A plugin gave " + profile.name() + " a profile clients cannot read", e);
            return NOBODY;
        }
    }
}
