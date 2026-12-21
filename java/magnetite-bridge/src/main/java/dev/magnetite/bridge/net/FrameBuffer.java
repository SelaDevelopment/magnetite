package dev.magnetite.bridge.net;

import io.netty.buffer.UnpooledByteBufAllocator;
import io.netty.buffer.UnpooledHeapByteBuf;

/** The bytes of one frame in a buffer that grows. The allocator does not count it. */
final class FrameBuffer extends UnpooledHeapByteBuf {

    FrameBuffer(byte[] bytes) {
        super(UnpooledByteBufAllocator.DEFAULT, bytes, Integer.MAX_VALUE);
    }
}
