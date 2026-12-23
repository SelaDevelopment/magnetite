package dev.magnetite.bridge.net;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelDuplexHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelPromise;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.net.InetSocketAddress;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;
import net.minecraft.network.Connection;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/** Passive player channels. */
class PassiveChannelTest {

    private static final AtomicLong IDS = new AtomicLong(5000);
    private static final ValueLayout.OfInt LENGTH = ValueLayout.JAVA_INT_UNALIGNED.withOrder(ByteOrder.LITTLE_ENDIAN);
    private static final InetSocketAddress REMOTE = new InetSocketAddress("127.0.0.1", 50001);

    /** One emit seen by the sink. */
    private record Emit(long connection, int kind, List<byte[]> frames) {
    }

    private final BlockingQueue<Emit> emits = new LinkedBlockingQueue<>();
    private final AtomicInteger hooks = new AtomicInteger();

    @BeforeEach
    void recordSink() {
        PlayerChannels.useSink((connection, kind, value, frames) -> {
            if (kind == FrameSink.HANDLED) {
                return;
            }
            List<byte[]> copies = new ArrayList<>();
            for (ByteBuf f : frames) {
                byte[] b = new byte[f.readableBytes()];
                f.getBytes(f.readerIndex(), b);
                copies.add(b);
            }
            emits.add(new Emit(connection, kind, copies));
        });
        PlayerChannels.useHooker(player -> {
            hooks.incrementAndGet();
            return true;
        });
    }

    @AfterEach
    void restore() {
        PlayerChannels.useHooker(player -> false);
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

    @Test
    void aPluginHandlerSwitchesThePassiveChannelOnce() {
        long id = IDS.incrementAndGet();
        PlayerChannel channel = PlayerChannels.passive(id, REMOTE, 7, true, true);
        try {
            assertTrue(channel.isPassive());
            assertEquals(7, channel.player());
            List<String> names = channel.pipeline().names();
            assertTrue(names.indexOf("decrypt") < names.indexOf("splitter"), names.toString());
            assertTrue(names.indexOf("splitter") < names.indexOf("decompress"), names.toString());
            assertTrue(names.indexOf("decoder") < names.indexOf("encoder"), names.toString());
            assertTrue(names.indexOf("encoder") < names.indexOf("packet_handler"), names.toString());
            ConnectionHandler connection = channel.packetHandler();
            assertTrue(connection != null && channel.pipeline().get("packet_handler") == connection,
                "the connection is the packet handler at once");
            assertTrue(connection instanceof Connection c && c.channel == channel,
                "the connection holds the channel");
            assertTrue(PlayerChannels.connections().contains(connection));
            assertEquals(null, PlayerChannels.get(id), "passive channels get no frames");

            channel.pipeline().addBefore("packet_handler", "plugin", new ChannelDuplexHandler());
            assertEquals(1, hooks.get());
            assertFalse(channel.isPassive());
            assertSame(channel, PlayerChannels.get(id), "frames find the channel");
            channel.pipeline().addLast("other", new ChannelDuplexHandler());
            assertEquals(1, hooks.get(), "one switch per connection");
        } finally {
            channel.closeQuietly();
        }
    }

    @Test
    void anOldSessionLeavesTheChannelOfANewOne() {
        UUID account = UUID.randomUUID();
        PlayerChannel old = PlayerChannels.passive(IDS.incrementAndGet(), REMOTE, 10, false, false);
        PlayerChannel fresh = PlayerChannels.passive(IDS.incrementAndGet(), REMOTE, 11, false, false);
        try {
            PlayerChannels.put(account, old);
            PlayerChannels.put(account, fresh);
            PlayerChannels.unbind(account, old);
            assertSame(fresh, PlayerChannels.of(account));
            assertTrue(fresh.isOpen());
            PlayerChannels.unbind(account, fresh);
            assertNull(PlayerChannels.of(account));
        } finally {
            old.closeQuietly();
            fresh.closeQuietly();
        }
    }

    @Test
    void vanillaHandlerChangesKeepTheChannelPassive() {
        PlayerChannel channel = PlayerChannels.passive(IDS.incrementAndGet(), REMOTE, 8, false, false);
        try {
            channel.pipeline().addAfter("prepender", "compress", new ChannelDuplexHandler());
            assertEquals(0, hooks.get());
            assertTrue(channel.isPassive());
        } finally {
            channel.closeQuietly();
        }
    }

    @Test
    void withoutMinecraftClassesHandlersSeeFramesAndTheBytesStayExact() throws InterruptedException {
        long id = IDS.incrementAndGet();
        PlayerChannel channel = PlayerChannels.passive(id, REMOTE, 9, false, false);
        List<byte[]> written = new CopyOnWriteArrayList<>();
        List<byte[]> read = new CopyOnWriteArrayList<>();
        channel.pipeline().addBefore("packet_handler", "plugin", new ChannelDuplexHandler() {
            @Override
            public void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
                ByteBuf frame = (ByteBuf) msg;
                written.add(ByteBufUtil.getBytes(frame));
                // A plugin may send another frame in place of one.
                if (frame.getByte(frame.readerIndex()) == 43) {
                    frame.release();
                    msg = Unpooled.wrappedBuffer(new byte[] {43, 9});
                }
                ctx.write(msg, promise);
            }

            @Override
            public void channelRead(ChannelHandlerContext ctx, Object msg) {
                read.add(ByteBufUtil.getBytes((ByteBuf) msg));
                ctx.fireChannelRead(msg);
            }
        });
        try (Arena arena = Arena.ofConfined()) {
            byte[] first = {42, 1, 2, 3};
            PlayerChannels.frames(id, PlayerChannels.FOR_CLIENT, pack(arena, first, new byte[] {43, 1}));
            Emit out = next(id);
            assertEquals(FrameSink.TO_CLIENT, out.kind());
            assertEquals(2, out.frames().size());
            assertArrayEquals(first, out.frames().get(0), "an untouched frame passes unchanged");
            assertArrayEquals(new byte[] {43, 9}, out.frames().get(1), "a replaced frame goes out");
            assertArrayEquals(first, written.get(0));

            PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, pack(arena, new byte[] {12, 9}));
            Emit in = next(id);
            assertEquals(FrameSink.TO_SERVER, in.kind());
            assertArrayEquals(new byte[] {12, 9}, in.frames().get(0));
            assertArrayEquals(new byte[] {12, 9}, read.get(0));
        } finally {
            channel.closeQuietly();
        }
    }
}
