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
        MemorySegment out = SCRATCH.get().reserve(total);
        long off = 0;
        for (ByteBuf frame : frames) {
            int n = frame.readableBytes();
            out.set(LENGTH, off, n);
            off += 4;
            copy(frame, out, off, n);
            off += n;
        }
        try {
            int rc = (int) handle.invokeExact(connection, kind, value, out, (int) total);
            if (rc < -1) {
                LOGGER.fine("Rust refused frames for connection " + connection + " with " + rc);
            }
        } catch (Throwable t) {
            LOGGER.log(Level.SEVERE, "channel_emit failed", t);
        }
    }

    private static void copy(ByteBuf frame, MemorySegment out, long off, int n) {
        int from = frame.readerIndex();
        if (frame.hasArray()) {
            MemorySegment.copy(frame.array(), frame.arrayOffset() + from, out, JAVA_BYTE, off, n);
        } else if (frame.nioBufferCount() == 1) {
            MemorySegment.copy(MemorySegment.ofBuffer(frame.nioBuffer(from, n)), 0, out, off, n);
        } else {
            byte[] bytes = new byte[n];
            frame.getBytes(from, bytes);
            MemorySegment.copy(bytes, 0, out, JAVA_BYTE, off, n);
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

        MemorySegment reserve(long size) {
            if (segment.byteSize() < size) {
                arena.close();
                arena = Arena.ofConfined();
                segment = arena.allocate(Math.max(size, segment.byteSize() * 2));
            }
            return segment;
        }
    }
}
