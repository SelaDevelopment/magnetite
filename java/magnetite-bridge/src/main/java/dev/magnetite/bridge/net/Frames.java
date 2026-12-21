package dev.magnetite.bridge.net;

import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Packet frames packed into one array. */
public final class Frames {

    private static final VarHandle INT = MethodHandles.byteArrayViewVarHandle(int[].class, ByteOrder.BIG_ENDIAN);

    private static final int HEADER = 4;

    private final byte[] data;
    // Where each frame starts. One more entry marks the end.
    private final int[] starts;
    private final int count;

    private Frames(byte[] data, int[] starts, int count) {
        this.data = data;
        this.starts = starts;
        this.count = count;
    }

    /** Reads a batch with a little endian int length in front of each frame. */
    public static Frames of(byte[] batch) {
        int[] starts = new int[16];
        int count = 0;
        int at = 0;
        while (at + HEADER <= batch.length) {
            int length = batch[at] & 0xff | (batch[at + 1] & 0xff) << 8 | (batch[at + 2] & 0xff) << 16
                    | batch[at + 3] << 24;
            at += HEADER;
            if (length < 0 || length > batch.length - at) {
                at -= HEADER;
                break;
            }
            if (count + 1 == starts.length) {
                starts = Arrays.copyOf(starts, starts.length * 2);
            }
            starts[count++] = at;
            at += length;
        }
        starts[count] = at + HEADER;
        return new Frames(batch, starts, count);
    }

    /** Returns the number of frames. */
    public int count() {
        return count;
    }

    /** Returns the array all frames sit in. */
    public byte[] data() {
        return data;
    }

    /** Returns where a frame starts in the array. */
    public int start(int index) {
        return starts[index];
    }

    /** Returns where a frame ends in the array. */
    public int end(int index) {
        return starts[index + 1] - HEADER;
    }

    /** Returns the packet id at the start of a frame. A cut frame gives -1. */
    public int id(int index) {
        return varInt(start(index), end(index));
    }

    /** Returns the number right after the packet id. A cut frame gives -1. */
    public int second(int index) {
        return varInt(afterId(index), end(index));
    }

    /** Returns the whole int right after the packet id. A cut frame gives -1. */
    public int secondInt(int index) {
        int at = afterId(index);
        return at + Integer.BYTES > end(index) ? -1 : (int) INT.get(data, at);
    }

    private int afterId(int index) {
        int at = start(index);
        int end = end(index);
        while (at < end && data[at] < 0) {
            at++;
        }
        return at + 1;
    }

    private int varInt(int at, int end) {
        int value = 0;
        for (int shift = 0; shift < 35 && at < end; shift += 7) {
            byte b = data[at++];
            value |= (b & 0x7f) << shift;
            if (b >= 0) {
                return value;
            }
        }
        return -1;
    }

    /** Copies a frame. */
    public byte[] bytes(int index) {
        return Arrays.copyOfRange(data, start(index), end(index));
    }

    /** Tells whether a frame holds these bytes. */
    public boolean holds(int index, byte[] bytes) {
        return Arrays.equals(data, start(index), end(index), bytes, 0, bytes.length);
    }

    /** Returns a read only look at a frame. */
    public ByteBuf view(int index) {
        return Unpooled.wrappedBuffer(data, start(index), end(index) - start(index)).asReadOnly();
    }

    /** Copies a frame into a buffer that handlers may change and grow. */
    public ByteBuf buffer(int index) {
        return buffer(data, start(index), end(index) - start(index));
    }

    /** Copies bytes into a buffer that handlers may change and grow. */
    public static ByteBuf buffer(byte[] bytes, int from, int length) {
        return new FrameBuffer(Arrays.copyOfRange(bytes, from, from + length));
    }

    /** Returns every frame as a buffer of its own. */
    Batch batch() {
        Batch out = new Batch(count);
        for (int i = 0; i < count; i++) {
            out.add(buffer(i), false);
        }
        return out;
    }

    /** Copies every frame into a buffer of its own. */
    List<ByteBuf> buffers() {
        List<ByteBuf> out = new ArrayList<>(count);
        for (int i = 0; i < count; i++) {
            out.add(buffer(i));
        }
        return out;
    }
}
