package dev.magnetite.bridge.vanilla;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.common.collect.ImmutableMultimap;
import com.mojang.authlib.GameProfile;
import com.mojang.authlib.properties.Property;
import com.mojang.authlib.properties.PropertyMap;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.net.FrameSink;
import dev.magnetite.bridge.net.PacketInterest;
import dev.magnetite.bridge.net.PacketLayer;
import dev.magnetite.bridge.net.PlayerChannel;
import dev.magnetite.bridge.net.PlayerChannels;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.papermc.paper.network.ChannelInitializeListenerHolder;
import java.lang.foreign.MemorySegment;
import java.lang.reflect.Method;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BiConsumer;
import net.kyori.adventure.key.Key;
import net.minecraft.network.Connection;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.handshake.ClientIntent;
import net.minecraft.network.protocol.handshake.ClientIntentionPacket;
import net.minecraft.network.protocol.login.ClientboundKeyPacket;
import net.minecraft.network.protocol.login.ClientboundLoginFinishedPacket;
import net.minecraft.network.protocol.login.ServerboundHelloPacket;
import net.minecraft.network.protocol.login.ServerboundLoginAcknowledgedPacket;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import net.minecraft.server.network.ServerLoginPacketListenerImpl.State;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Logs players in the way plugins do that take the login over. */
@Tag("vanilla")
class LoginListenerVanillaTest {

    private static final Key KEY = Key.key("test", "login");
    private static final AtomicLong IDS = new AtomicLong(9000);
    private static final InetSocketAddress HERE = new InetSocketAddress("127.0.0.1", 50000);
    private static final InetSocketAddress FAR = new InetSocketAddress("10.0.0.9", 25565);
    private static final UUID ID = new UUID(1, 2);
    private static final Property SKIN = new Property("textures", "skin", null);
    private static final GameProfile PLAYER = new GameProfile(ID, ".Far Away",
            new PropertyMap(ImmutableMultimap.of("textures", SKIN)));
    private static final ServerboundHelloPacket HELLO = new ServerboundHelloPacket("Tester", new UUID(3, 4));

    /** One emit seen by the sink. */
    private record Emit(int kind, long value, List<byte[]> frames) {
    }

    private final BlockingQueue<Emit> emits = new LinkedBlockingQueue<>();
    private final AtomicReference<@Nullable Throwable> broken = new AtomicReference<>();
    private final long id = IDS.incrementAndGet();
    private @Nullable PacketLayer before;

    @BeforeEach
    void start() {
        PacketInterest.wantAll();
        before = PlayerChannels.layer();
        PlayerChannels.useLayer(new VanillaLayer());
        PlayerChannels.useSink((connection, kind, value, frames) -> {
            if (connection == id && kind != FrameSink.HANDLED) {
                emits.add(new Emit(kind, value, frames.stream().map(ByteBufUtil::getBytes).toList()));
            }
        });
    }

    @AfterEach
    void stop() {
        ChannelInitializeListenerHolder.removeListener(KEY);
        PlayerChannel channel = PlayerChannels.get(id);
        if (channel != null) {
            channel.close();
        }
        PlayerChannels.useLayer(before);
        assertNull(broken.get());
    }

    // Opens a connection whose hello goes to a plugin.
    private Connection open(BiConsumer<ChannelHandlerContext, Object> plugin) throws InterruptedException {
        ChannelInitializeListenerHolder.addListener(KEY, channel -> channel.pipeline().addBefore("packet_handler",
                "plugin", new ChannelInboundHandlerAdapter() {
                    @Override
                    public void channelRead(ChannelHandlerContext ctx, Object msg) {
                        if (!(msg instanceof ServerboundHelloPacket)) {
                            ctx.fireChannelRead(msg);
                            return;
                        }
                        try {
                            plugin.accept(ctx, msg);
                        } catch (RuntimeException | AssertionError e) {
                            broken.set(e);
                        }
                    }
                }));
        assertTrue(PlayerChannels.open(id, HERE, new InetSocketAddress("127.0.0.1", 25565)));
        assertEquals(FrameSink.OPENED, next().kind());
        client(Protocols.HANDSHAKE, handshake("localhost", ClientIntent.LOGIN));
        assertEquals(FrameSink.TO_SERVER, next().kind());
        return (Connection) PlayerChannels.get(id).packetHandler();
    }

    @SuppressWarnings("deprecation")
    private static ClientIntentionPacket handshake(String host, ClientIntent intent) {
        return new ClientIntentionPacket(1, host, 25565, intent);
    }

    private Emit next() throws InterruptedException {
        Emit emit = emits.poll(5, TimeUnit.SECONDS);
        assertNotNull(emit);
        return emit;
    }

    // Tells whether Rust hears nothing for a while.
    private boolean silent() throws InterruptedException {
        return emits.poll(300, TimeUnit.MILLISECONDS) == null;
    }

    private static byte[] frame(int state, int direction, Packet<?> packet) {
        ByteBuf out = Unpooled.buffer();
        VanillaRuntime.protocols().table(state, direction).codec.encode(out, packet);
        return ByteBufUtil.getBytes(out);
    }

    private void send(int direction, byte[] frame) {
        ByteBuf packed = Unpooled.buffer().writeIntLE(frame.length).writeBytes(frame);
        PlayerChannels.frames(id, direction, MemorySegment.ofArray(ByteBufUtil.getBytes(packed)));
    }

    private void client(int state, Packet<?> packet) {
        send(PlayerChannels.FROM_CLIENT, frame(state, Protocols.SERVERBOUND, packet));
    }

    private void server(Packet<?> packet) {
        send(PlayerChannels.FOR_CLIENT, frame(Protocols.LOGIN, Protocols.CLIENTBOUND, packet));
    }

    private static ServerLoginPacketListenerImpl listener(Connection connection) {
        return assertInstanceOf(ServerLoginPacketListenerImpl.class, connection.getPacketListener());
    }

    private static @Nullable Object call(ServerLoginPacketListenerImpl listener, String name, GameProfile profile) {
        try {
            Method method = ServerLoginPacketListenerImpl.class.getDeclaredMethod(name, GameProfile.class);
            method.setAccessible(true);
            return method.invoke(listener, profile);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    private static void vouch(ServerLoginPacketListenerImpl listener) {
        assertSame(PLAYER, call(listener, "callPlayerPreLoginEvents", PLAYER));
        call(listener, "startOfflineClientVerification", PLAYER);
    }

    private static Connection connection(ChannelHandlerContext ctx) {
        return (Connection) ctx.pipeline().get("packet_handler");
    }

    private static GameProfile profile(Emit emit) {
        ByteBuf in = Unpooled.wrappedBuffer(emit.frames().get(1));
        GameProfile profile = ByteBufCodecs.GAME_PROFILE.decode(in);
        assertFalse(in.isReadable());
        return profile;
    }

    @Test
    void theListenerFollowsTheLoginOfTheServer() throws InterruptedException {
        Connection connection = open(ChannelHandlerContext::fireChannelRead);
        ServerLoginPacketListenerImpl listener = listener(connection);
        assertEquals(State.HELLO, listener.state);
        assertFalse(listener.transferred);
        client(Protocols.LOGIN, HELLO);
        Emit hello = next();
        assertEquals(FrameSink.TO_SERVER, hello.kind());
        assertArrayEquals(frame(Protocols.LOGIN, Protocols.SERVERBOUND, HELLO), hello.frames().get(0));
        assertEquals("Tester", listener.requestedUsername);
        assertEquals(new UUID(3, 4), listener.requestedUuid);

        Class<?>[] answers = VanillaRuntime.protocols().table(Protocols.LOGIN, Protocols.CLIENTBOUND).classes;
        send(PlayerChannels.FOR_CLIENT, new byte[] {(byte) List.of(answers).indexOf(ClientboundKeyPacket.class)});
        assertEquals(FrameSink.TO_CLIENT, next().kind());
        assertEquals(State.KEY, listener.state);
        server(new ClientboundLoginFinishedPacket(PLAYER, ID, (byte) 0));
        assertEquals(FrameSink.TO_CLIENT, next().kind());
        assertEquals(State.PROTOCOL_SWITCHING, listener.state);
        assertEquals(PLAYER, listener.resolvedUserProfile);
        client(Protocols.LOGIN, ServerboundLoginAcknowledgedPacket.INSTANCE);
        assertEquals(FrameSink.TO_SERVER, next().kind());
        assertEquals(State.ACCEPTED, listener.state);
        assertTrue(silent());
    }

    @Test
    void aPluginFinishesTheLoginWithItsOwnProfile() throws InterruptedException {
        Connection connection = open((ctx, hello) -> {
            connection(ctx).address = FAR;
            vouch(listener(connection(ctx)));
            vouch(listener(connection(ctx)));
        });
        client(Protocols.LOGIN, HELLO);
        Emit login = next();
        assertEquals(FrameSink.LOGIN, login.kind());
        assertEquals(1, login.value());
        assertArrayEquals(new byte[] {10, 0, 0, 9, 0x63, (byte) 0xdd}, login.frames().get(0));
        assertEquals(PLAYER, profile(login));
        assertEquals(State.VERIFYING, listener(connection).state);
        assertTrue(silent());
    }

    @Test
    void aPluginThatOnlySetsTheFieldsFinishesTheLogin() throws InterruptedException {
        open((ctx, hello) -> {
            ServerLoginPacketListenerImpl listener = listener(connection(ctx));
            listener.resolvedUserProfile = PLAYER;
            listener.state = State.VERIFYING;
        });
        client(Protocols.LOGIN, HELLO);
        Emit login = null;
        for (int i = 0; i < 100 && login == null; i++) {
            ServerThread.runQueued();
            login = emits.poll(50, TimeUnit.MILLISECONDS);
        }
        assertNotNull(login);
        assertEquals(FrameSink.LOGIN, login.kind());
        assertEquals(1, login.value());
        assertEquals(PLAYER, profile(login));
    }

    @Test
    void aHelloAPluginKeepsLetsNobodyIn() throws InterruptedException {
        open((ctx, hello) -> { });
        for (int i = 0; i < 6; i++) {
            client(Protocols.LOGIN, HELLO);
            assertNull(emits.poll(50, TimeUnit.MILLISECONDS));
            ServerThread.runQueued();
        }
        assertTrue(silent());
    }

    @Test
    void nobodyVouchesOnceTheServerKnowsThePlayer() throws InterruptedException {
        open((ctx, hello) -> {
            ctx.fireChannelRead(hello);
            vouch(listener(connection(ctx)));
        });
        client(Protocols.LOGIN, HELLO);
        assertEquals(FrameSink.TO_SERVER, next().kind());
        ServerThread.runQueued();
        assertTrue(silent());
    }

    @Test
    void whatPluginsPutOnTheConnectionReachesTheServerFirst() throws InterruptedException {
        open((ctx, hello) -> {
            connection(ctx).spoofedUUID = ID;
            connection(ctx).spoofedProfile = new Property[] {SKIN};
            listener(connection(ctx)).iKnowThisMayNotBeTheBestIdeaButPleaseDisableUsernameValidation = true;
            ctx.fireChannelRead(hello);
        });
        client(Protocols.LOGIN, HELLO);
        Emit login = next();
        assertEquals(FrameSink.LOGIN, login.kind());
        assertEquals(2, login.value());
        assertEquals(0, login.frames().get(0).length);
        assertEquals(new GameProfile(ID, "Tester", PLAYER.properties()), profile(login));
        assertEquals(FrameSink.TO_SERVER, next().kind());
        assertTrue(silent());
    }

    /** The listener of a plugin that knows one player itself. */
    private static final class OwnListener extends ServerLoginPacketListenerImpl {

        OwnListener(Connection connection) {
            super(null, connection, false);
        }

        @Override
        public void handleHello(ServerboundHelloPacket packet) {
            if (packet.name().equals("Tester")) {
                super.handleHello(new ServerboundHelloPacket("Changed", packet.profileId()));
            } else {
                vouch(this);
            }
        }
    }

    @Test
    void aListenerOfAPluginGetsThePackets() throws InterruptedException {
        Connection connection = open(ChannelHandlerContext::fireChannelRead);
        connection.setListener(new OwnListener(connection));
        client(Protocols.LOGIN, HELLO);
        Emit hello = next();
        assertEquals(FrameSink.TO_SERVER, hello.kind());
        assertTrue(new String(hello.frames().get(0), StandardCharsets.UTF_8).contains("Changed"));
        assertEquals("Changed", listener(connection).requestedUsername);
        assertTrue(silent());
    }

    @Test
    void aListenerOfAPluginVouches() throws InterruptedException {
        Connection connection = open(ChannelHandlerContext::fireChannelRead);
        connection.setListener(new OwnListener(connection));
        client(Protocols.LOGIN, new ServerboundHelloPacket("Other", ID));
        Emit login = next();
        assertEquals(FrameSink.LOGIN, login.kind());
        assertEquals(PLAYER, profile(login));
        assertTrue(silent());
    }

    @Test
    void aPluginRefusesThePlayer() throws InterruptedException {
        open((ctx, hello) -> listener(connection(ctx)).disconnect("\u00a7cNo entry"));
        client(Protocols.LOGIN, HELLO);
        Emit told = next();
        assertEquals(FrameSink.TO_CLIENT, told.kind());
        assertTrue(new String(told.frames().get(0), StandardCharsets.UTF_8).contains("No entry"));
        assertEquals(FrameSink.CLOSED, next().kind());
    }

    @Test
    void longHostsOfProxiesReachPlugins() {
        ClientIntentionPacket packet = handshake("h".repeat(20_000), ClientIntent.TRANSFER);
        byte[] frame = frame(Protocols.HANDSHAKE, Protocols.SERVERBOUND, packet);
        PacketLayer.Session session = new VanillaLayer().session(false);
        assertEquals(packet, session.fromClient(Unpooled.wrappedBuffer(frame)));
    }
}
