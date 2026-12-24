package dev.magnetite.bridge.net;

import io.netty.buffer.ByteBuf;
import java.util.List;

/** Where frames and signals leave the Java pipelines toward Rust. */
@FunctionalInterface
public interface FrameSink {

    /** Answer to an open. */
    int OPENED = 0;
    /** Frames that passed the pipeline toward the server. */
    int TO_SERVER = 1;
    /** Frames that passed the pipeline toward the client. */
    int TO_CLIENT = 2;
    /** Compression starts after the frames sent so far. */
    int COMPRESSION = 3;
    /** Encryption starts after the frames sent so far. */
    int ENCRYPTION = 4;
    /** The channel closed. */
    int CLOSED = 5;
    /** A handler failed. */
    int FAULT = 6;
    /** This many batches for the client passed the handlers. */
    int HANDLED = 7;
    /** What plugins settled about the login. */
    int LOGIN = 8;
    /** The key and the first register of a direction. The value is 1 for what the client gets. */
    int KEY = 9;
    /** This many batches from the client passed the handlers. */
    int TAKEN = 10;

    /** Hands frames or a signal to Rust. The frames are only read. */
    void emit(long connection, int kind, long value, List<ByteBuf> frames);
}
