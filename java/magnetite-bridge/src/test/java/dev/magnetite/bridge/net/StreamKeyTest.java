package dev.magnetite.bridge.net;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.netty.channel.ChannelDuplexHandler;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.util.ReferenceCountUtil;
import io.papermc.paper.network.ChannelInitializeListenerHolder;
import java.lang.foreign.MemorySegment;
import java.net.InetSocketAddress;
import java.security.GeneralSecurityException;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Consumer;
import javax.crypto.Cipher;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import net.kyori.adventure.key.Key;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/** Hands the encryption of plugins to Rust. */
class StreamKeyTest {

    private static final Key KEY = Key.key("test", "keys");
    private static final AtomicLong IDS = new AtomicLong(7000);
    private static final InetSocketAddress HERE = new InetSocketAddress("127.0.0.1", 50000);

    /** One emit seen by the sink. */
    private record Emit(int kind, long value, List<byte[]> frames) {
    }

    /** A handler that encrypts itself. */
    private static final class OwnCipher extends ChannelDuplexHandler {
        final Cipher cipher;

        OwnCipher(Cipher cipher) {
            this.cipher = cipher;
        }
    }

    private final BlockingQueue<Emit> emits = new LinkedBlockingQueue<>();
    private final long id = IDS.incrementAndGet();

    @BeforeEach
    void start() {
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
    }

    private static byte[] bytes(int length, int first) {
        byte[] out = new byte[length];
        for (int i = 0; i < length; i++) {
            out[i] = (byte) (first + i);
        }
        return out;
    }

    private static Cipher cipher(String kind, int mode, byte[] key, byte[] iv) {
        try {
            Cipher cipher = Cipher.getInstance(kind);
            cipher.init(mode, new SecretKeySpec(key, "AES"), new IvParameterSpec(iv));
            return cipher;
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException(e);
        }
    }

    private static Cipher stream(int mode, int first) {
        return cipher("AES/CFB8/NoPadding", mode, bytes(16, first), bytes(16, first + 50));
    }

    // Opens a connection whose plugin acts on the first frame of the client.
    private void open(Consumer<ChannelHandlerContext> plugin) throws InterruptedException {
        ChannelInitializeListenerHolder.addListener(KEY, channel -> channel.pipeline().addBefore("packet_handler",
                "plugin", new ChannelInboundHandlerAdapter() {
                    @Override
                    public void channelRead(ChannelHandlerContext ctx, Object msg) {
                        ReferenceCountUtil.release(msg);
                        ctx.pipeline().writeAndFlush(Unpooled.wrappedBuffer(new byte[] {1}));
                        // This one waits for the next flush.
                        ctx.pipeline().write(Unpooled.wrappedBuffer(new byte[] {2}));
                        plugin.accept(ctx);
                        ctx.pipeline().writeAndFlush(Unpooled.wrappedBuffer(new byte[] {3}));
                    }
                }));
        assertTrue(PlayerChannels.open(id, HERE, new InetSocketAddress("127.0.0.1", 25565)));
        assertEquals(FrameSink.OPENED, next().kind());
        PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, MemorySegment.ofArray(new byte[] {1, 0, 0, 0, 7}));
    }

    private Emit next() throws InterruptedException {
        Emit emit = emits.poll(5, TimeUnit.SECONDS);
        assertNotNull(emit);
        return emit;
    }

    private void assertSent(int... frames) throws InterruptedException {
        for (int at = 0; at < frames.length;) {
            Emit sent = next();
            assertEquals(FrameSink.TO_CLIENT, sent.kind());
            for (byte[] frame : sent.frames()) {
                assertArrayEquals(new byte[] {(byte) frames[at++]}, frame);
            }
        }
    }

    private void assertKey(int way, int first) throws InterruptedException {
        Emit given = next();
        assertEquals(FrameSink.KEY, given.kind());
        assertEquals(way, given.value());
        assertEquals(2, given.frames().size());
        assertArrayEquals(bytes(16, first), given.frames().get(0));
        assertArrayEquals(bytes(16, first + 50), given.frames().get(1));
    }

    private void assertSwitched() throws InterruptedException {
        assertSent(1, 2);
        assertKey(0, 10);
        assertKey(1, 30);
        assertSent(3);
        List<String> names = PlayerChannels.get(id).pipeline().names();
        assertTrue(names.contains("decrypt") && names.indexOf("decrypt") < names.indexOf("splitter"));
        assertTrue(names.contains("encrypt") && names.indexOf("encrypt") < names.indexOf("prepender"));
        assertTrue(PlayerChannels.get(id).isEncrypted());
        assertNull(emits.poll(200, TimeUnit.MILLISECONDS));
    }

    @Test
    void aKeyCountsForWhatFollowsIt() throws InterruptedException {
        open(ctx -> {
            PlayerChannel channel = assertInstanceOf(PlayerChannel.class, ctx.channel());
            channel.encrypt(new StreamKey(false, bytes(16, 10), bytes(16, 60)));
            channel.encrypt(new StreamKey(true, bytes(16, 30), bytes(16, 80)));
        });
        assertSwitched();
    }

    @Test
    void rustRunsTheCipherHandlersOfPlugins() throws InterruptedException {
        open(ctx -> {
            ctx.pipeline().addBefore("splitter", "decrypt", new OwnCipher(stream(Cipher.DECRYPT_MODE, 10)));
            ctx.pipeline().addBefore("prepender", "encrypt", new OwnCipher(stream(Cipher.ENCRYPT_MODE, 30)));
        });
        assertSwitched();
    }

    @Test
    void cipherHandlersFromAnotherThreadCount() throws InterruptedException {
        open(ctx -> { });
        assertSent(1, 2, 3);
        PlayerChannel channel = PlayerChannels.get(id);
        channel.pipeline().addBefore("splitter", "decrypt", new OwnCipher(stream(Cipher.DECRYPT_MODE, 10)));
        assertKey(0, 10);
    }

    @Test
    void theCipherHandlersOfTheServerComeWithTheConfirmation() throws InterruptedException {
        BlockingQueue<List<String>> names = new LinkedBlockingQueue<>();
        ChannelInitializeListenerHolder.addListener(KEY, channel -> channel.pipeline().addBefore("packet_handler",
                "plugin", new ChannelInboundHandlerAdapter() {
                    @Override
                    public void channelRead(ChannelHandlerContext ctx, Object msg) {
                        ctx.fireChannelRead(msg);
                        // A translator with keys of its own takes both away right after the packet.
                        names.add(ctx.pipeline().names());
                        if (ctx.pipeline().get("decrypt") != null) {
                            ctx.pipeline().remove("decrypt");
                            ctx.pipeline().remove("encrypt");
                        }
                    }
                }));
        assertTrue(PlayerChannels.open(id, HERE, new InetSocketAddress("127.0.0.1", 25565)));
        assertEquals(FrameSink.OPENED, next().kind());
        byte[] frame = {1, 0, 0, 0, 7};
        for (boolean confirms : new boolean[] {false, true, false}) {
            if (confirms) {
                PlayerChannels.event(id, PlayerChannels.EVENT_CONFIRM, 0);
            }
            PlayerChannels.frames(id, PlayerChannels.FROM_CLIENT, MemorySegment.ofArray(frame));
            assertEquals(FrameSink.TO_SERVER, next().kind());
            List<String> now = names.poll(5, TimeUnit.SECONDS);
            assertNotNull(now);
            assertEquals(confirms, now.contains("decrypt"));
            assertEquals(confirms, now.contains("encrypt"));
        }
    }

    @Test
    void handlersWithOtherCiphersStay() throws InterruptedException {
        AtomicReference<ChannelHandler> own = new AtomicReference<>();
        open(ctx -> {
            own.set(new OwnCipher(cipher("AES/CTR/NoPadding", Cipher.ENCRYPT_MODE, bytes(16, 1), bytes(16, 2))));
            ctx.pipeline().addFirst("own", own.get());
        });
        assertSent(1, 2, 3);
        assertSame(own.get(), PlayerChannels.get(id).pipeline().get("own"));
    }

    @Test
    void aKeyOfAnotherLengthEndsTheConnection() throws InterruptedException {
        open(ctx -> ctx.pipeline().addBefore("prepender", "encrypt", new OwnCipher(
                cipher("AES/CFB8/NoPadding", Cipher.ENCRYPT_MODE, bytes(32, 1), bytes(16, 2)))));
        assertSent(1);
        assertEquals(FrameSink.FAULT, next().kind());
        for (Emit emit = emits.poll(200, TimeUnit.MILLISECONDS); emit != null; emit = emits.poll()) {
            assertTrue(emit.kind() != FrameSink.KEY);
        }
        for (int length : new int[] {0, 1, 15, 17, 24, 32}) {
            assertThrows(IllegalArgumentException.class, () -> new StreamKey(true, new byte[length], new byte[16]));
            assertThrows(IllegalArgumentException.class, () -> new StreamKey(true, new byte[16], new byte[length]));
        }
    }

    @Test
    void nothingChangesTheEncryptionOnceThePlayerPlays() throws InterruptedException {
        open(ctx -> { });
        assertSent(1, 2, 3);
        PlayerChannel channel = PlayerChannels.get(id);
        channel.enterPlay();
        assertThrows(IllegalStateException.class,
                () -> channel.encrypt(new StreamKey(true, new byte[16], new byte[16])));
        channel.pipeline().addFirst("own", new OwnCipher(stream(Cipher.ENCRYPT_MODE, 10)));
        assertNull(emits.poll(200, TimeUnit.MILLISECONDS));
    }

    @Test
    void aUsedCipherGoesOnWhereItIs() throws GeneralSecurityException {
        for (int used : new int[] {0, 1, 15, 16, 17, 100}) {
            Cipher cipher = stream(Cipher.ENCRYPT_MODE, 3);
            cipher.update(bytes(used, 9));
            StreamKey key = StreamKey.of(true, cipher);
            Cipher next = cipher("AES/CFB8/NoPadding", Cipher.ENCRYPT_MODE, key.key(), key.iv());
            byte[] text = bytes(40, 21);
            assertTrue(Arrays.equals(cipher.update(text), next.update(text)));
        }
    }
}
