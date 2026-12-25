package dev.magnetite.bridge.net;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.destroystokyo.paper.profile.PlayerProfile;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelDuplexHandler;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.ChannelPipeline;
import io.netty.channel.ChannelPromise;
import io.netty.channel.EventLoop;
import io.netty.handler.codec.MessageToMessageDecoder;
import io.netty.handler.codec.MessageToMessageEncoder;
import io.netty.util.ReferenceCountUtil;
import io.papermc.paper.network.ChannelInitializeListenerHolder;
import io.papermc.paper.network.ConnectionEvent;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.reflect.Field;
import java.lang.reflect.Proxy;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.UnaryOperator;
import net.kyori.adventure.key.Key;
import net.minecraft.network.Connection;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/** Routes frames through real channels. */
class PlayerChannelTest {

    private static final Key KEY = Key.key("test", "injector");
    private static final AtomicLong IDS = new AtomicLong(1000);
    private static final ValueLayout.OfInt LENGTH = ValueLayout.JAVA_INT_UNALIGNED.withOrder(ByteOrder.LITTLE_ENDIAN);
    private static final InetSocketAddress REMOTE = new InetSocketAddress("127.0.0.1", 50000);
    private static final InetSocketAddress LOCAL = new InetSocketAddress("127.0.0.1", 25565);

    /** One emit seen by the sink. */
    private record Emit(long connection, int kind, long value, List<byte[]> frames) {
    }

    private final BlockingQueue<Emit> emits = new LinkedBlockingQueue<>();
    private final AtomicInteger handled = new AtomicInteger();

    @BeforeEach
    void recordSink() {
        PlayerChannels.useSink((connection, kind, value, frames) -> {
            if (kind == FrameSink.HANDLED) {
                handled.addAndGet((int) value);
                return;
            }
            List<byte[]> copies = new ArrayList<>();
            for (ByteBuf f : frames) {
                byte[] b = new byte[f.readableBytes()];
                f.getBytes(f.readerIndex(), b);
                copies.add(b);
            }
            emits.add(new Emit(connection, kind, value, copies));
        });
    }

    @AfterEach
    void removeListener() {
        ChannelInitializeListenerHolder.removeListener(KEY);
    }

    private Emit next(long connection) throws InterruptedException {
        for (;;) {
            Emit e = emits.poll(5, TimeUnit.SECONDS);
            if (e == null) {
                throw new AssertionError("no emit for " + connection);
            }
            if (e.connection() == connection) {
                return e;
            }
        }
    }

    private static MemorySegment pack(Arena arena, byte[]... frames) {
        long size = 0;
        for (byte[] f : frames) {
            size += 4 + f.length;
        }
        MemorySegment out = arena.allocate(size);
        long off = 0;
        for (byte[] f : frames) {
            out.set(LENGTH, off, f.length);
            MemorySegment.copy(f, 0, out, ValueLayout.JAVA_BYTE, off + 4, f.length);
            off += 4 + f.length;
        }
        return out;
    }

    private long open(boolean expectHooked) throws InterruptedException {
        long id = IDS.incrementAndGet();
        assertTrue(PlayerChannels.open(id, REMOTE, LOCAL));
        Emit opened = next(id);
        assertEquals(FrameSink.OPENED, opened.kind());
        assertEquals(expectHooked ? 1 : 0, opened.value());
        return id;
    }

    @Test
    void finishedBatchesOfTheClientAreReportedTogether() throws InterruptedException {
        ChannelInitializeListenerHolder.addListener(KEY, ch -> ch.pipeline().addLast("quiet",
                new MessageToMessageDecoder<ByteBuf>() {
                    @Override
                    protected void decode(ChannelHandlerContext ctx, ByteBuf msg, List<Object> out) {
                        throw new IllegalStateException("broken");
                    }
                }));
        long id = open(true);
        try (Arena arena = Arena.ofConfined()) {
            // Batches count even when their packets fail or come after a fault.
            for (int i = 0; i < 600; i++) {
                PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, pack(arena, new byte[] {1, 2}));
            }
            PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, pack(arena, new byte[100_000]));
        }
        List<Long> taken = new ArrayList<>();
        while (taken.size() < 3) {
            Emit e = next(id);
            if (e.kind() == FrameSink.TAKEN) {
                taken.add(e.value());
            }
        }
        assertEquals(List.of(256L, 256L, 89L), taken);
    }

    @Test
    void noListenerMeansNoChannel() {
        assertFalse(PlayerChannels.open(IDS.incrementAndGet(), REMOTE, LOCAL));
    }

    @Test
    void listenerWithoutHandlersLeavesTheConnectionUnhooked() throws InterruptedException {
        AtomicReference<List<String>> names = new AtomicReference<>();
        ChannelInitializeListenerHolder.addListener(KEY, ch -> names.set(ch.pipeline().names()));
        long id = open(false);
        // The initializer and the Netty tail also show up in the names.
        assertEquals(PlayerChannel.INITIAL_NAMES,
                names.get().stream().filter(PlayerChannel.VANILLA_NAMES::contains).toList());
        assertEquals(null, PlayerChannels.get(id));
    }

    @Test
    void viaStyleCodecsTransformBothDirections() throws InterruptedException {
        // The codecs sit before decoder and before outbound_config at init time.
        ChannelInitializeListenerHolder.addListener(KEY, ch -> {
            ch.pipeline().addBefore("outbound_config", "via-encoder", new MessageToMessageEncoder<ByteBuf>() {
                @Override
                protected void encode(ChannelHandlerContext ctx, ByteBuf msg, List<Object> out) {
                    ByteBuf copy = ctx.alloc().buffer().writeBytes(msg);
                    copy.setByte(0, copy.getByte(0) + 1);
                    out.add(copy);
                }
            });
            ch.pipeline().addBefore("decoder", "via-decoder", new MessageToMessageDecoder<ByteBuf>() {
                @Override
                protected void decode(ChannelHandlerContext ctx, ByteBuf msg, List<Object> out) {
                    if (msg.getByte(0) == 9) {
                        return;
                    }
                    ByteBuf copy = ctx.alloc().buffer().writeBytes(msg);
                    copy.setByte(0, copy.getByte(0) - 1);
                    out.add(copy);
                }
            });
        });
        long id = open(true);
        PlayerChannel channel = PlayerChannels.get(id);
        assertTrue(channel != null && channel.isHooked());
        assertEquals(REMOTE, channel.remoteAddress());
        try (Arena arena = Arena.ofConfined()) {
            PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, pack(arena, new byte[] {9, 1}, new byte[] {5, 2}));
            Emit in = next(id);
            assertEquals(FrameSink.TO_SERVER, in.kind());
            assertArrayEquals(new byte[] {4, 2}, in.frames().get(0), "the dropped frame never arrives");
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {1, 7}, new byte[] {2}));
            Emit out = next(id);
            assertEquals(FrameSink.TO_CLIENT, out.kind());
            assertEquals(2, out.frames().size(), "one flush carries the whole batch");
            assertArrayEquals(new byte[] {2, 7}, out.frames().get(0));
            assertArrayEquals(new byte[] {3}, out.frames().get(1));
        }
        assertTrue(channel.pipeline().names().contains("encoder"), "outbound_config became the encoder");
        assertTrue(channel.pipeline().names().indexOf("via-encoder") < channel.pipeline().names().indexOf("encoder"));
    }

    @Test
    void compressionMovesHandlersLikePaper() throws InterruptedException {
        List<Object> events = new ArrayList<>();
        ChannelInitializeListenerHolder.addListener(KEY, ch -> ch.pipeline().addBefore("decoder", "plugin",
                new ChannelDuplexHandler() {
                    @Override
                    public void userEventTriggered(ChannelHandlerContext ctx, Object evt) {
                        events.add(evt);
                        ctx.pipeline().addAfter("decompress", "plugin-after", new ChannelDuplexHandler());
                        ctx.fireUserEventTriggered(evt);
                    }
                }));
        long id = open(true);
        PlayerChannels.event(id, PlayerChannels.EVENT_ENCRYPTION, 0);
        assertEquals(FrameSink.ENCRYPTION, next(id).kind());
        PlayerChannels.event(id, PlayerChannels.EVENT_COMPRESSION, 256);
        Emit marker = next(id);
        assertEquals(FrameSink.COMPRESSION, marker.kind());
        assertEquals(256, marker.value());
        assertEquals(List.of(ConnectionEvent.COMPRESSION_THRESHOLD_SET), events);
        List<String> names = PlayerChannels.get(id).pipeline().names();
        assertTrue(names.indexOf("decrypt") < names.indexOf("splitter"));
        assertTrue(names.indexOf("splitter") < names.indexOf("decompress"));
        assertTrue(names.indexOf("prepender") < names.indexOf("compress"));
        assertTrue(names.indexOf("encrypt") < names.indexOf("prepender"));
    }

    @Test
    void closeFromEitherSide() throws InterruptedException {
        AtomicReference<Channel> seen = new AtomicReference<>();
        ChannelInitializeListenerHolder.addListener(KEY, ch -> {
            seen.set(ch);
            ch.pipeline().addAfter("splitter", "plugin_out", new ChannelDuplexHandler() {
                @Override
                public void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
                    ctx.write(msg, promise);
                }
            });
        });
        long rustSide = open(true);
        PlayerChannels.event(rustSide, PlayerChannels.EVENT_CLOSE, 0);
        assertEquals(FrameSink.CLOSED, next(rustSide).kind());
        assertTrue(seen.get().closeFuture().awaitUninterruptibly(5000));
        for (int i = 0; i < 100 && PlayerChannels.get(rustSide) != null; i++) {
            Thread.sleep(10);
        }
        assertEquals(null, PlayerChannels.get(rustSide));

        long pluginSide = open(true);
        seen.get().close();
        assertEquals(FrameSink.CLOSED, next(pluginSide).kind());
    }

    @Test
    void aHandlerFaultLetsRustDisconnectFirst() throws InterruptedException {
        AtomicReference<Channel> seen = new AtomicReference<>();
        ChannelInitializeListenerHolder.addListener(KEY, ch -> {
            seen.set(ch);
            ch.pipeline().addBefore("decoder", "plugin", new ChannelDuplexHandler() {
                @Override
                public void channelRead(ChannelHandlerContext ctx, Object msg) {
                    ReferenceCountUtil.release(msg);
                    throw new IllegalStateException("boom");
                }
            });
        });
        long id = open(true);
        try (Arena arena = Arena.ofConfined()) {
            PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, pack(arena, new byte[] {1}, new byte[] {2}));
            Emit fault = next(id);
            assertEquals(FrameSink.FAULT, fault.kind());
            assertEquals("java.lang.IllegalStateException: boom", new String(fault.frames().get(0), StandardCharsets.UTF_8));
            // The disconnect packet Rust sends next still passes.
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {29}));
            Emit out = next(id);
            assertEquals(FrameSink.TO_CLIENT, out.kind(), "the second frame of the batch was not read");
            assertArrayEquals(new byte[] {29}, out.frames().get(0));
        }
        // A second fault closes at once.
        seen.get().pipeline().fireExceptionCaught(new IllegalStateException("again"));
        assertEquals(FrameSink.CLOSED, next(id).kind());
    }

    @Test
    void noBindingWithoutAHookedConnection() {
        assertEquals(null, PlayerChannels.of(UUID.randomUUID()));
    }

    @Test
    void pluginWritesFromTheTailReachRust() throws InterruptedException {
        AtomicReference<Channel> seen = new AtomicReference<>();
        ChannelInitializeListenerHolder.addListener(KEY, ch -> {
            seen.set(ch);
            ch.pipeline().addBefore("outbound_config", "plugin", new ChannelDuplexHandler());
        });
        long id = open(true);
        seen.get().writeAndFlush(Unpooled.wrappedBuffer(new byte[] {42, 1}));
        Emit out = next(id);
        assertEquals(FrameSink.TO_CLIENT, out.kind());
        assertArrayEquals(new byte[] {42, 1}, out.frames().get(0));
    }

    // The id of a packet everyone near gets.
    private static final byte WIDE = 77;

    // A packet object of the layer below.
    private record Message(byte[] bytes) {
    }

    // A layer whose packets are plain messages.
    private static final class MessageLayer implements PacketLayer, PacketLayer.Session {

        @Override
        public ConnectionHandler packetHandler(Channel channel) {
            return new Connection(channel);
        }

        @Override
        public Session session(boolean play) {
            return this;
        }

        @Override
        public ServerCommonPacketListenerImpl pending(ConnectionHandler handler, PlayerProfile profile) {
            throw new UnsupportedOperationException();
        }

        @Override
        public byte[] account(String name, String digest, @Nullable InetAddress address) {
            return new byte[0];
        }

        @Override
        public @Nullable ServerCommonPacketListenerImpl playing(CraftPlayer player) {
            return null;
        }

        @Override
        public void bind(CraftPlayer player, ConnectionHandler handler) {
        }

        @Override
        public Object fromClient(ByteBuf frame) {
            return frame;
        }

        @Override
        public Batch forClient(Frames frames, boolean objects) {
            Batch out = new Batch(0);
            for (int i = 0; i < frames.count(); i++) {
                out.add(new Message(frames.bytes(i)), frames.id(i) == WIDE);
            }
            return out;
        }

        @Override
        public boolean clientFrames(Object msg, List<ByteBuf> out) {
            return msg instanceof Message m && out.add(Unpooled.wrappedBuffer(m.bytes()));
        }

        @Override
        public ByteBuf serverFrame(Object msg) {
            return msg instanceof ByteBuf b ? b : null;
        }

        @Override
        public void enterPlay() {
        }

        @Override
        public boolean inPlay() {
            return true;
        }

        @Override
        public ChannelHandler decoder() {
            return new PacketCodec.Decoder();
        }

        @Override
        public ChannelHandler encoder() {
            return new PacketCodec.Encoder();
        }

        @Override
        public void align(ChannelPipeline pipeline) {
        }
    }

    // A stand-in for an interface that runs the given answer and passes other calls on.
    private static <T> T wrap(Class<T> type, T real, String name, UnaryOperator<Object[]> answer, Object fixed) {
        return type.cast(Proxy.newProxyInstance(type.getClassLoader(), new Class<?>[] {type}, (p, m, args) -> {
            if (m.getName().equals(name) && fixed != null) {
                return fixed;
            }
            return m.invoke(real, m.getName().equals(name) ? answer.apply(args) : args);
        }));
    }

    @Test
    void aChannelPutOnTheConnectionSeesEachPacketOnTheServerThread() throws Exception {
        boolean before = PlayerChannels.stopped;
        PlayerChannels.stopped = false;
        try {
            sendThroughAWrappedChannel(true);
        } finally {
            PlayerChannels.stopped = before;
        }
    }

    @Test
    void aStoppedServerStillSendsTheLastPacketsBeforeTheClose() throws Exception {
        boolean before = PlayerChannels.stopped;
        PlayerChannels.stopped = true;
        try {
            sendThroughAWrappedChannel(false);
        } finally {
            PlayerChannels.stopped = before;
        }
    }

    @Test
    void aBatchCountsAsDoneWhenAPluginFailsOnAPacket() throws Exception {
        boolean before = PlayerChannels.stopped;
        PlayerChannels.stopped = true;
        ChannelInitializeListenerHolder.addListener(KEY,
                ch -> ch.pipeline().addBefore("decoder", "plugin", new ChannelDuplexHandler()));
        PlayerChannels.useLayer(new MessageLayer());
        try (Arena arena = Arena.ofConfined()) {
            long id = open(true);
            PlayerChannel channel = PlayerChannels.get(id);
            assertTrue(channel != null);
            AtomicInteger sent = new AtomicInteger();
            EventLoop loop = wrap(EventLoop.class, channel.eventLoop(), "execute", args -> {
                if (sent.getAndIncrement() == 0) {
                    throw new IllegalStateException("boom");
                }
                return args;
            }, null);
            ((Connection) channel.packetHandler()).channel = wrap(Channel.class, channel, "eventLoop", null, loop);
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {1}, new byte[] {2}));
            for (int i = 0; i < 100 && handled.get() == 0; i++) {
                Thread.sleep(20);
            }
            assertEquals(1, handled.get());
            assertEquals(2, sent.get());
        } finally {
            PlayerChannels.useLayer(null);
            PlayerChannels.stopped = before;
        }
    }

    @Test
    void aPluginWritesNothingToTheClientBeforeTheLoginPacket() throws Exception {
        AtomicReference<Channel> seen = new AtomicReference<>();
        ChannelInitializeListenerHolder.addListener(KEY, ch -> {
            seen.set(ch);
            ch.pipeline().addBefore("outbound_config", "plugin", new ChannelDuplexHandler());
        });
        try (Arena arena = Arena.ofConfined()) {
            long id = open(true);
            PlayerChannels.event(id, PlayerChannels.EVENT_PLAY, 0);
            seen.get().writeAndFlush(Unpooled.wrappedBuffer(new byte[] {42})).sync();
            assertNull(emits.poll(100, TimeUnit.MILLISECONDS));
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {51}, new byte[] {66}));
            assertEquals(List.of(51, 66, 42), sent(id, 3));
            seen.get().writeAndFlush(Unpooled.wrappedBuffer(new byte[] {43}));
            assertEquals(List.of(43), sent(id, 1));
        }
    }

    @Test
    void aPluginNeverOvertakesPacketsThatWaitForTheServerThread() throws Exception {
        boolean before = PlayerChannels.stopped;
        PlayerChannels.stopped = false;
        ChannelInitializeListenerHolder.addListener(KEY,
                ch -> ch.pipeline().addBefore("decoder", "plugin", new ChannelDuplexHandler()));
        PlayerChannels.useLayer(new MessageLayer());
        try (Arena arena = Arena.ofConfined()) {
            long id = open(true);
            PlayerChannel channel = PlayerChannels.get(id);
            assertTrue(channel != null);
            ((Connection) channel.packetHandler()).channel = wrap(Channel.class, channel, "none", null, null);
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {1}));
            // The write is done for the plugin even while the Server thread is busy.
            channel.eventLoop().submit(() -> { }).sync();
            channel.writeAndFlush(new Message(new byte[] {42})).sync();
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {2}));
            channel.eventLoop().submit(() -> { }).sync();
            channel.writeAndFlush(new Message(new byte[] {43})).sync();
            assertNull(emits.poll(100, TimeUnit.MILLISECONDS));
            PlayerChannels.runWaiting();
            assertEquals(List.of(1, 42, 2, 43), sent(id, 4));
        } finally {
            PlayerChannels.useLayer(null);
            PlayerChannels.stopped = before;
        }
    }

    // The first byte of the next frames for the client.
    private List<Integer> sent(long id, int count) throws InterruptedException {
        List<Integer> sent = new ArrayList<>();
        while (sent.size() < count) {
            Emit e = next(id);
            assertEquals(FrameSink.TO_CLIENT, e.kind());
            e.frames().forEach(f -> sent.add((int) f[0]));
        }
        return sent;
    }

    private void sendThroughAWrappedChannel(boolean running) throws Exception {
        ChannelInitializeListenerHolder.addListener(KEY,
                ch -> ch.pipeline().addBefore("decoder", "plugin", new ChannelDuplexHandler()));
        PlayerChannels.useLayer(new MessageLayer());
        try (Arena arena = Arena.ofConfined()) {
            long id = open(true);
            PlayerChannel channel = PlayerChannels.get(id);
            assertTrue(channel != null && channel.packetHandler() instanceof Connection);
            List<Integer> seen = new CopyOnWriteArrayList<>();
            List<Thread> threads = new CopyOnWriteArrayList<>();
            EventLoop loop = wrap(EventLoop.class, channel.eventLoop(), "execute", args -> {
                for (Field f : args[0].getClass().getDeclaredFields()) {
                    if (f.getType() == Object.class) {
                        f.setAccessible(true);
                        try {
                            seen.add((int) ((Message) f.get(args[0])).bytes()[0]);
                        } catch (IllegalAccessException e) {
                            throw new IllegalStateException(e);
                        }
                        threads.add(Thread.currentThread());
                    }
                }
                return args;
            }, null);
            ((Connection) channel.packetHandler()).channel = wrap(Channel.class, channel, "eventLoop", null, loop);
            assertTrue(channel.isWrapped());

            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {WIDE, 1}, new byte[] {WIDE, 2}));
            if (running) {
                assertEquals(2, next(id).frames().size(), "packets for everyone near need no Server thread");
            }
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT,
                    pack(arena, new byte[] {1}, new byte[] {WIDE}, new byte[] {2}));
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, new byte[] {WIDE}, new byte[] {3}));
            PlayerChannels.event(id, PlayerChannels.EVENT_CLOSE, 0);
            if (running) {
                assertNull(emits.poll(200, TimeUnit.MILLISECONDS), "nothing leaves before the Server thread ran");
            }
            List<Integer> sent = new ArrayList<>();
            boolean closed = false;
            for (int i = 0; i < 100 && !closed; i++) {
                if (running) {
                    PlayerChannels.runWaiting();
                }
                for (Emit e = emits.poll(20, TimeUnit.MILLISECONDS); e != null; e = emits.poll()) {
                    closed |= e.kind() == FrameSink.CLOSED;
                    if (e.kind() == FrameSink.TO_CLIENT) {
                        assertFalse(closed, "the close waits for the packets before it");
                        e.frames().forEach(f -> sent.add((int) f[0]));
                    }
                }
            }
            assertTrue(closed);
            assertEquals(List.of(1, 2, 3), seen);
            int wide = WIDE;
            assertEquals(List.of(1, wide, 2, wide, 3), running ? sent : sent.subList(2, sent.size()));
            assertEquals(3, handled.get(), "every batch is reported once");
            if (running) {
                assertEquals(Set.of(Thread.currentThread()), Set.copyOf(threads));
            }
        } finally {
            PlayerChannels.useLayer(null);
        }
    }

    @Test
    void listeningPipelineHandlersSeeEveryConnection() throws InterruptedException {
        // A handler on the listening channel hooks each child.
        Channel server = PlayerChannels.listen(LOCAL).channel();
        server.pipeline().addFirst("plugin_server", new ChannelInboundHandlerAdapter() {
            @Override
            public void channelRead(ChannelHandlerContext ctx, Object msg) {
                ((Channel) msg).pipeline().addLast("plugin_init", new ChannelInboundHandlerAdapter() {
                    @Override
                    public void channelRegistered(ChannelHandlerContext child) {
                        child.pipeline().addBefore("decoder", "plugin_decoder", new ChannelDuplexHandler());
                        child.pipeline().remove(this);
                        child.fireChannelRegistered();
                    }
                });
                ctx.fireChannelRead(msg);
            }
        });
        try {
            long id = open(true);
            PlayerChannel channel = PlayerChannels.get(id);
            assertTrue(channel != null);
            List<String> names = channel.pipeline().names();
            assertTrue(names.contains("plugin_decoder"), names.toString());
            assertFalse(names.contains("plugin_init"), names.toString());
            ConnectionHandler connection = channel.packetHandler();
            assertTrue(connection != null && channel.pipeline().get("packet_handler") == connection,
                "the packet handler is the connection");
            assertTrue(connection instanceof Connection c && c.channel == channel,
                "the connection holds the channel");
            assertTrue(PlayerChannels.connections().contains(connection));
            try (Arena arena = Arena.ofConfined()) {
                PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, pack(arena, new byte[] {7, 3}));
                Emit in = next(id);
                assertEquals(FrameSink.TO_SERVER, in.kind());
                assertArrayEquals(new byte[] {7, 3}, in.frames().get(0));
            }
            channel.close();
            assertEquals(FrameSink.CLOSED, next(id).kind());
            for (int i = 0; i < 100 && PlayerChannels.connections().contains(connection); i++) {
                Thread.sleep(10);
            }
            assertFalse(PlayerChannels.connections().contains(connection), "closed connections leave the list");
        } finally {
            server.pipeline().remove("plugin_server");
        }
        assertFalse(PlayerChannels.open(IDS.incrementAndGet(), REMOTE, LOCAL), "no hook left");
    }
}
