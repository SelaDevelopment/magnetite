package dev.magnetite.bridge.net;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import java.io.ByteArrayOutputStream;
import org.junit.jupiter.api.Test;

/** Reads packed frames. */
class FramesTest {

    private static byte[] packed(byte[]... frames) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        for (byte[] frame : frames) {
            for (int shift = 0; shift < 32; shift += 8) {
                out.write(frame.length >> shift);
            }
            out.writeBytes(frame);
        }
        return out.toByteArray();
    }

    @Test
    void framesComeOutAsTheyWentIn() {
        byte[][] in = new byte[40][];
        for (int i = 0; i < in.length; i++) {
            in[i] = new byte[i * 7];
            if (i > 0) {
                in[i][0] = (byte) i;
            }
        }
        Frames frames = Frames.of(packed(in));
        assertEquals(in.length, frames.count());
        for (int i = 0; i < in.length; i++) {
            assertArrayEquals(in[i], frames.bytes(i));
            assertArrayEquals(in[i], ByteBufUtil.getBytes(frames.view(i)));
            assertTrue(frames.holds(i, in[i]));
            assertEquals(i == 0 ? -1 : i, frames.id(i));
        }
        assertFalse(frames.holds(3, in[4]));
        assertEquals(300, Frames.of(packed(new byte[] {(byte) 0xac, 2, 9})).id(0));
        assertEquals(0, Frames.of(new byte[0]).count());
    }

    @Test
    void aCutBatchKeepsItsWholeFrames() {
        byte[] whole = packed(new byte[] {1, 2}, new byte[] {3, 4, 5});
        byte[] cut = new byte[whole.length - 1];
        System.arraycopy(whole, 0, cut, 0, cut.length);
        Frames frames = Frames.of(cut);
        assertEquals(1, frames.count());
        assertArrayEquals(new byte[] {1, 2}, frames.bytes(0));
        assertEquals(1, frames.buffers().size());
    }

    @Test
    void handlersMayGrowABuffer() {
        Frames frames = Frames.of(packed(new byte[] {1, 2}));
        ByteBuf buffer = frames.buffer(0);
        buffer.clear().writeBytes(new byte[100]);
        assertEquals(100, buffer.readableBytes());
        assertArrayEquals(new byte[] {1, 2}, frames.bytes(0));
        buffer.release();
    }
}
