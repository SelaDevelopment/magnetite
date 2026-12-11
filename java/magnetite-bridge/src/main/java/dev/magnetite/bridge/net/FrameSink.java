package dev.magnetite.bridge.net;

import io.netty.buffer.ByteBuf;
import java.util.List;

/** Where frames and signals leave the Java pipelines toward Rust. */
@FunctionalInterface
public interface FrameSink {

    /** Answer to an open, the value is 1 when a plugin hooked the connection. */
    int OPENED = 0;
    /** Frames that passed the pipeline toward the server. */
    int TO_SERVER = 1;
    /** Frames that passed the pipeline toward the client. */
    int TO_CLIENT = 2;
    /** Compression starts after the frames sent so far, the value is the threshold or minus one. */
    int COMPRESSION = 3;
    /** Encryption starts after the frames sent so far. */
    int ENCRYPTION = 4;
    /** The channel closed, Rust ends the connection once the frames sent so far are out. */
    int CLOSED = 5;
    /** A handler failed, the one frame is the exception text. */
    int FAULT = 6;

    /** Hands frames or a signal to Rust. The frames are only read, the caller releases them. */
    void emit(long connection, int kind, long value, List<ByteBuf> frames);
}
