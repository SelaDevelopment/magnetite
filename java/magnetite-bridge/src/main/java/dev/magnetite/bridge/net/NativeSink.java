package dev.magnetite.bridge.net;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;

import dev.magnetite.bridge.NativeTable;
import io.netty.buffer.ByteBuf;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.invoke.MethodHandle;
import java.nio.ByteOrder;
import java.util.List;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.jspecify.annotations.Nullable;

/** Hands frames to Rust through the channel_emit downcall. */
final class NativeSink {

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final ValueLayout.OfInt LENGTH = ValueLayout.JAVA_INT_UNALIGNED.withOrder(ByteOrder.LITTLE_ENDIAN);
    private static final ThreadLocal<Scratch> SCRATCH = ThreadLocal.withInitial(Scratch::new);
    private static volatile @Nullable MethodHandle emit;

    private NativeSink() {
    }

    /** Packs the frames with a little endian int length in front of each and calls Rust. */
    static void emitFrames(long connection, int kind, long value, List<ByteBuf> frames) {
        MethodHandle handle = handle();
        if (handle == null) {
            return;
        }
        long total = 0;
        for (ByteBuf frame : frames) {
            total += 4 + frame.readableBytes();
        }
        if (total > Integer.MAX_VALUE) {
            LOGGER.warning("Dropping " + frames.size() + " frames of " + total + " bytes for connection " + connection);
            return;
        }
        Scratch scratch = SCRATCH.get();
        MemorySegment out = scratch.reserve(total);
        byte[] packed = scratch.packed;
        int off = 0;
        for (ByteBuf frame : frames) {
            int n = frame.readableBytes();
            if (off + 4 + n > packed.length) {
                off = scratch.pass(off);
                if (4 + n > packed.length) {
                    scratch.pass(frame, n);
                    continue;
                }
            }
            packed[off] = (byte) n;
            packed[off + 1] = (byte) (n >> 8);
            packed[off + 2] = (byte) (n >> 16);
            packed[off + 3] = (byte) (n >> 24);
            frame.getBytes(frame.readerIndex(), packed, off + 4, n);
            off += 4 + n;
        }
        scratch.pass(off);
        try {
            int rc = (int) handle.invokeExact(connection, kind, value, out, (int) total);
            if (rc < -1) {
                LOGGER.fine("Rust refused frames for connection " + connection + " with " + rc);
            }
        } catch (Throwable t) {
            LOGGER.log(Level.SEVERE, "channel_emit failed", t);
        }
    }

    private static @Nullable MethodHandle handle() {
        MethodHandle h = emit;
        if (h == null) {
            try {
                h = NativeTable.current().downcallOrNull(NativeTable.Slot.CHANNEL_EMIT);
            } catch (IllegalStateException e) {
                return null;
            }
            emit = h;
        }
        return h;
    }

    /** A native buffer per event loop thread that grows as needed. */
    private static final class Scratch {
        private Arena arena = Arena.ofConfined();
        private MemorySegment segment = arena.allocate(64 * 1024);
        // Short frames gather here first.
        final byte[] packed = new byte[16 * 1024];
        private long at;

        MemorySegment reserve(long size) {
            if (segment.byteSize() < size) {
                arena.close();
                arena = Arena.ofConfined();
                segment = arena.allocate(Math.max(size, segment.byteSize() * 2));
            }
            at = 0;
            return segment;
        }

        // Moves the gathered bytes over and starts again.
        int pass(int length) {
            MemorySegment.copy(packed, 0, segment, JAVA_BYTE, at, length);
            at += length;
            return 0;
        }

        // Copies one long frame.
        void pass(ByteBuf frame, int length) {
            segment.set(LENGTH, at, length);
            frame.getBytes(frame.readerIndex(), segment.asSlice(at + 4, length).asByteBuffer());
            at += 4 + length;
        }
    }
}
