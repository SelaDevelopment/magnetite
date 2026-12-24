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
import com.mojang.authlib.minecraft.SessionService;
import com.mojang.authlib.properties.Property;
import com.mojang.authlib.properties.PropertyMap;
import com.mojang.authlib.services.ProfileResult;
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
import io.netty.channel.ChannelPipeline;
import io.netty.channel.DefaultChannelId;
import io.papermc.paper.network.ChannelInitializeListenerHolder;
import java.lang.foreign.MemorySegment;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.security.SecureRandom;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.BiConsumer;
import javax.crypto.Cipher;
import javax.crypto.spec.SecretKeySpec;
import net.kyori.adventure.key.Key;
import net.minecraft.network.CipherDecoder;
import net.minecraft.network.CipherEncoder;
import net.minecraft.network.Connection;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.handshake.ClientIntent;
import net.minecraft.network.protocol.handshake.ClientIntentionPacket;
import net.minecraft.network.protocol.login.ClientboundApplyOptionsPacket;
import net.minecraft.network.protocol.login.ClientboundKeyPacket;
import net.minecraft.network.protocol.login.ClientboundLoginDisconnectPacket;
import net.minecraft.network.protocol.login.ClientboundLoginFinishedPacket;
import net.minecraft.network.protocol.login.ServerboundHelloPacket;
import net.minecraft.network.protocol.login.ServerboundKeyPacket;
import net.minecraft.network.protocol.login.ServerboundLoginAcknowledgedPacket;
import net.minecraft.network.protocol.login.ServerboundOptionsAppliedPacket;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import net.minecraft.server.network.ServerLoginPacketListenerImpl.State;
import net.minecraft.util.crypto.CryptException;
import net.minecraft.util.crypto.PublicPeerInfo;
import net.minecraft.util.crypto.SessionKeyExchange;
import net.minecraft.util.crypto.SessionKeys;
import net.minecraft.util.crypto.StreamCryptoUtils;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Tag;
import org.junit.jupiter.api.Test;

/** Logs players in the way plugins do that take the login over. */
@Tag("vanilla")
class LoginListenerVanillaTest {

    private static final int PROTOCOL = 1;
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
        SessionCheck.use(null);
        assertNull(broken.get());
    }

    // Opens a connection whose hello goes to a plugin.
    private Connection open(BiConsumer<ChannelHandlerContext, Object> plugin) throws InterruptedException {
        return open(Set.of(ServerboundHelloPacket.class), plugin);
    }

    // Opens a connection where a plugin gets some packets.
    private Connection open(Set<Class<?>> wanted, BiConsumer<ChannelHandlerContext, Object> plugin)
            throws InterruptedException {
        ChannelInitializeListenerHolder.addListener(KEY, channel -> channel.pipeline().addBefore("packet_handler",
                "plugin", new ChannelInboundHandlerAdapter() {
                    @Override
                    public void channelRead(ChannelHandlerContext ctx, Object msg) {
                        if (!wanted.contains(msg.getClass())) {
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
        client(Protocols.LOGIN, HELLO);
        for (int i = 0; i < 6; i++) {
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

    // The keys the client gets out of the exchange.
    private static SessionKeys answer(ClientboundKeyPacket asked, SessionKeyExchange client) {
        return client.createSessionKeys(new PublicPeerInfo(asked.serverKey(), asked.serverId()));
    }

    private static SessionKeyExchange client(ClientboundKeyPacket asked) {
        return SessionKeyExchange.createClientSide("Tester", PROTOCOL, asked.salt(), asked.shouldAuthenticate());
    }

    private static SessionKeyExchange exchange() {
        SecureRandom random = new SecureRandom();
        return new SessionKeyExchange.ServerSideFactory(random, 0)
                .createServerSide(DefaultChannelId.newInstance(), "server", PROTOCOL, true);
    }

    private static ClientboundKeyPacket question(SessionKeyExchange exchange) {
        return new ClientboundKeyPacket(exchange.commonInfo().salt(), "server", exchange.publicKey(),
                exchange.commonInfo().authenticationRequested());
    }

    private Packet<?> told() throws InterruptedException {
        Emit told = next();
        assertEquals(FrameSink.TO_CLIENT, told.kind());
        return (Packet<?>) VanillaRuntime.protocols().table(Protocols.LOGIN, Protocols.CLIENTBOUND).codec
                .decode(Unpooled.wrappedBuffer(told.frames().get(0)));
    }

    // Checks that Rust got what the client encrypts and decrypts with.
    private void assertKeys(SessionKeys keys) throws InterruptedException {
        StreamCryptoUtils.IVPair starts = new StreamCryptoUtils.IVGenerator(keys.computeIntegrityDigest())
                .generatePair();
        Emit inbound = next();
        assertEquals(FrameSink.KEY, inbound.kind());
        assertEquals(0, inbound.value());
        assertArrayEquals(keys.outboundStreamKey(SessionKeyExchange.DEFAULT_CLIENT_SIDE).getEncoded(),
                inbound.frames().get(0));
        assertArrayEquals(starts.clientToServer().getIV(), inbound.frames().get(1));
        Emit outbound = next();
        assertEquals(FrameSink.KEY, outbound.kind());
        assertEquals(1, outbound.value());
        assertArrayEquals(keys.inboundStreamKey(SessionKeyExchange.DEFAULT_CLIENT_SIDE).getEncoded(),
                outbound.frames().get(0));
        assertArrayEquals(starts.serverToClient().getIV(), outbound.frames().get(1));
    }

    // Runs the whole exchange of a plugin that starts the encryption in its own way.
    private void exchangeKeys(BiConsumer<Connection, Cipher[]> start) throws InterruptedException {
        SessionKeyExchange exchange = exchange();
        AtomicReference<SessionKeys> agreed = new AtomicReference<>();
        Connection connection = open(Set.of(ServerboundHelloPacket.class, ServerboundKeyPacket.class,
                ServerboundOptionsAppliedPacket.class), (ctx, msg) -> {
                    if (msg instanceof ServerboundHelloPacket) {
                        connection(ctx).send(question(exchange));
                    } else if (msg instanceof ServerboundKeyPacket key) {
                        SessionKeys keys = exchange.createSessionKeys(new PublicPeerInfo(key.clientKey(), "Tester"));
                        assertArrayEquals(keys.computeIntegrityDigest(), key.signature());
                        agreed.set(keys);
                        connection(ctx).send(new ClientboundApplyOptionsPacket((byte) 1));
                    } else {
                        SessionKeys keys = agreed.get();
                        StreamCryptoUtils.IVPair starts = new StreamCryptoUtils.IVGenerator(
                                keys.computeIntegrityDigest()).generatePair();
                        try {
                            start.accept(connection(ctx), new Cipher[] {
                                StreamCryptoUtils.getCipher(Cipher.DECRYPT_MODE, keys.streamBToA(),
                                        starts.clientToServer()),
                                StreamCryptoUtils.getCipher(Cipher.ENCRYPT_MODE, keys.streamAToB(),
                                        starts.serverToClient())});
                        } catch (CryptException e) {
                            throw new IllegalStateException(e);
                        }
                        ctx.fireChannelRead(HELLO);
                    }
                });
        client(Protocols.LOGIN, HELLO);
        ClientboundKeyPacket asked = assertInstanceOf(ClientboundKeyPacket.class, told());
        assertEquals(State.HELLO, listener(connection).state);
        SessionKeyExchange own = client(asked);
        SessionKeys keys = answer(asked, own);
        client(Protocols.LOGIN, new ServerboundKeyPacket(own.publicKey(), keys.computeIntegrityDigest()));
        assertInstanceOf(ClientboundApplyOptionsPacket.class, told());
        client(Protocols.LOGIN, ServerboundOptionsAppliedPacket.INSTANCE);
        assertKeys(keys);
        Emit hello = next();
        assertEquals(FrameSink.TO_SERVER, hello.kind());
        assertArrayEquals(frame(Protocols.LOGIN, Protocols.SERVERBOUND, HELLO), hello.frames().get(0));
        assertTrue(silent());
    }

    @Test
    void aPluginRunsTheKeyExchangeAndGoesOnWithTheHello() throws InterruptedException {
        exchangeKeys((connection, ciphers) -> {
            connection.setEncryptionKey(ciphers[0], ciphers[1]);
            // Only the first call counts.
            connection.setEncryptionKey(ciphers[0], ciphers[1]);
        });
    }

    @Test
    void aPluginEncryptsEachDirectionByItself() throws InterruptedException {
        exchangeKeys((connection, ciphers) -> {
            connection.setInboundEncryptionKey(ciphers[0]);
            connection.setOutboundEncryptionKey(ciphers[1]);
        });
    }

    @Test
    void aPluginPutsTheCipherHandlersInThePipeline() throws InterruptedException {
        exchangeKeys((connection, ciphers) -> {
            ChannelPipeline pipeline = connection.channel.pipeline();
            pipeline.addBefore("splitter", "decrypt", new CipherDecoder(ciphers[0]));
            pipeline.addBefore("prepender", "encrypt", new CipherEncoder(ciphers[1]));
        });
    }

    @Test
    void oneKeyCountsForBothDirections() throws InterruptedException {
        byte[] key = new byte[16];
        new SecureRandom().nextBytes(key);
        open((ctx, hello) -> connection(ctx).setupEncryption(new SecretKeySpec(key, "AES")));
        client(Protocols.LOGIN, HELLO);
        for (int way = 0; way < 2; way++) {
            Emit given = next();
            assertEquals(FrameSink.KEY, given.kind());
            assertEquals(way, given.value());
            assertArrayEquals(key, given.frames().get(0));
            assertArrayEquals(key, given.frames().get(1));
        }
        assertTrue(silent());
    }

    // Makes the listener wait for the key of the client.
    private static void expectKey(ServerLoginPacketListenerImpl listener, SessionKeyExchange exchange) {
        try {
            Field field = ServerLoginPacketListenerImpl.class.getDeclaredField("sessionKeyExchange");
            field.setAccessible(true);
            field.set(listener, exchange);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
        listener.requestedUsername = "Tester";
        listener.state = State.KEY;
    }

    // Lets the listener finish the exchange a plugin started.
    private SessionKeys askThroughTheListener(@Nullable GameProfile account) throws InterruptedException {
        AtomicReference<String> digest = new AtomicReference<>();
        SessionCheck.use((SessionService) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {SessionService.class}, (proxy, method, args) -> {
                    assertEquals("hasJoinedServer", method.getName());
                    assertEquals("Tester", args[0]);
                    assertEquals(digest.get(), args[1]);
                    return account == null ? null : new ProfileResult(account);
                }));
        SessionKeyExchange exchange = exchange();
        Connection connection = open((ctx, hello) -> {
            expectKey(listener(connection(ctx)), exchange);
            connection(ctx).send(question(exchange));
        });
        client(Protocols.LOGIN, HELLO);
        ClientboundKeyPacket asked = assertInstanceOf(ClientboundKeyPacket.class, told());
        assertEquals(State.KEY, listener(connection).state);
        SessionKeyExchange own = client(asked);
        SessionKeys keys = answer(asked, own);
        digest.set(keys.computeKeysAuthenticationDigest());
        client(Protocols.LOGIN, new ServerboundKeyPacket(own.publicKey(), keys.computeIntegrityDigest()));
        return keys;
    }

    @Test
    void theListenerFinishesTheExchangeOfAPlugin() throws InterruptedException {
        SessionKeys keys = askThroughTheListener(PLAYER);
        assertInstanceOf(ClientboundApplyOptionsPacket.class, told());
        client(Protocols.LOGIN, ServerboundOptionsAppliedPacket.INSTANCE);
        assertKeys(keys);
        Emit login = next();
        assertEquals(FrameSink.LOGIN, login.kind());
        assertEquals(1, login.value());
        assertEquals(PLAYER, profile(login));
        assertTrue(silent());
    }

    @Test
    void theListenerRefusesAClientWithoutTheAccount() throws InterruptedException {
        askThroughTheListener(null);
        assertTrue(assertInstanceOf(ClientboundLoginDisconnectPacket.class, told()).toString()
                .contains("unverified_username"));
        assertEquals(FrameSink.CLOSED, next().kind());
    }

    @Test
    void aSecondHelloDoesNotGetPastAPluginThatKeepsTheFirst() throws InterruptedException {
        AtomicBoolean kept = new AtomicBoolean();
        open((ctx, hello) -> {
            if (kept.getAndSet(true)) {
                ctx.fireChannelRead(hello);
            }
        });
        client(Protocols.LOGIN, HELLO);
        client(Protocols.LOGIN, HELLO);
        assertEquals(FrameSink.FAULT, next().kind());
        assertTrue(silent());
    }

    @Test
    void aWrongSignatureEndsTheExchangeOfAPlugin() throws InterruptedException {
        open((ctx, hello) -> expectKey(listener(connection(ctx)), exchange()));
        client(Protocols.LOGIN, HELLO);
        client(Protocols.LOGIN, new ServerboundKeyPacket(exchange().publicKey(), new byte[32]));
        assertEquals(FrameSink.FAULT, next().kind());
        assertTrue(silent());
    }

    @Test
    void longHostsOfProxiesReachPlugins() {
        ClientIntentionPacket packet = handshake("h".repeat(20_000), ClientIntent.TRANSFER);
        byte[] frame = frame(Protocols.HANDSHAKE, Protocols.SERVERBOUND, packet);
        PacketLayer.Session session = new VanillaLayer().session(false);
        assertEquals(packet, session.fromClient(Unpooled.wrappedBuffer(frame)));
    }
}
