package dev.magnetite.bridge.api;

import dev.magnetite.api.block.BatchResult;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.Map;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

/** The block batches Rust has not finished yet. */
public final class BlockBatches {

    /** The host call of the block batch service. */
    static final int CALL = 171;

    private static final int SUBMIT = 0;
    private static final int DONE = 1;

    private static final AtomicLong IDS = new AtomicLong();
    private static final Map<Long, CompletableFuture<BatchResult>> WAITING = new ConcurrentHashMap<>();

    private BlockBatches() {
    }

    /** Hands the writes of a batch to Rust. The physics flag and the lighting mode go in front of them. */
    static CompletableFuture<BatchResult> submit(int world, int physics, int lighting, byte[] writes) {
        long id = IDS.incrementAndGet();
        CompletableFuture<BatchResult> future = new CompletableFuture<>();
        WAITING.put(id, future);
        byte[] request = new Wire.Writer().i32(SUBMIT).i64(id).i32(physics).i32(lighting).raw(writes).toBytes();
        if (!HostCall.call(CALL, world, request).ok()) {
            WAITING.remove(id);
            throw new IllegalStateException("The world of the block batch is closed");
        }
        return future;
    }

    /** Completes the futures of the batches that landed. Server thread only. */
    public static void poll() {
        if (WAITING.isEmpty()) {
            return;
        }
        int count;
        do {
            HostCall.Result r = HostCall.ask(CALL, 0, new Wire.Writer().i32(DONE).toBytes());
            if (!r.ok()) {
                return;
            }
            Wire.Reader in = r.reader();
            count = in.i32();
            for (int i = 0; i < count; i++) {
                CompletableFuture<BatchResult> future = WAITING.remove(in.i64());
                BatchResult result = new BatchResult(in.i64(), in.i32(), in.i64(), in.i64(), in.i64(), in.i64());
                if (future != null) {
                    future.complete(result);
                }
            }
        } while (count > 0);
    }
}
