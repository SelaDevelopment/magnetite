package dev.magnetite.bridge.world;

import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicBoolean;

/** The chunks of a world plugins wait for or keep loaded. */
public final class ChunkLoads {

    private static final Set<ChunkLoads> BUSY = ConcurrentHashMap.newKeySet();
    private static final int ASK = 2;

    private final MagnetiteWorld world;
    private final Map<Long, CompletableFuture<Boolean>> waiting = new ConcurrentHashMap<>();
    private final Set<Long> kept = ConcurrentHashMap.newKeySet();
    private final AtomicBoolean told = new AtomicBoolean();

    ChunkLoads(MagnetiteWorld world) {
        this.world = world;
    }

    private static long key(int x, int z) {
        return (long) x << 32 | z & 0xFFFFFFFFL;
    }

    /** Loads a chunk. The answer comes on the Server thread and is false when there is no such chunk. */
    CompletableFuture<Boolean> load(int x, int z, boolean generate) {
        if (!generate) {
            CompletableFuture<Boolean> out = new CompletableFuture<>();
            ServerThread.soon(() -> {
                if (world.isChunkGenerated(x, z)) {
                    load(x, z, true).thenAccept(out::complete);
                } else {
                    out.complete(false);
                }
            });
            return out;
        }
        CompletableFuture<Boolean> out = waiting.computeIfAbsent(key(x, z), k -> new CompletableFuture<>());
        BUSY.add(this);
        if (told.compareAndSet(false, true)) {
            ServerThread.soon(this::run);
        }
        return out;
    }

    /** Keeps a chunk loaded for a while. */
    void keep(int x, int z) {
        kept.add(key(x, z));
        BUSY.add(this);
    }

    /** Asks for the chunks that are still missing. */
    public static void tick() {
        for (ChunkLoads loads : BUSY) {
            BUSY.remove(loads);
            loads.run();
        }
    }

    private void run() {
        told.set(false);
        List<Long> wanted = new ArrayList<>(waiting.keySet());
        List<Long> all = new ArrayList<>(wanted);
        for (Long key : kept) {
            kept.remove(key);
            all.add(key);
        }
        if (all.isEmpty()) {
            return;
        }
        Wire.Writer in = new Wire.Writer().i32(ASK).i32(all.size());
        for (int i = 0; i < all.size(); i++) {
            long key = all.get(i);
            in.i32((int) (key >> 32)).i32((int) key).i32(i < wanted.size() ? 1 : 0);
        }
        HostCall.Result r = HostCall.call(HostCall.SECTIONS, world.rustId(), in.toBytes());
        if (!r.ok() && r.code() != Abi.NOT_NOW) {
            wanted.forEach(key -> finish(key, false));
            return;
        }
        world.chunksChanged();
        Wire.Reader out = r.reader();
        for (Long key : wanted) {
            if (r.ok() && out.i32() != 0) {
                finish(key, true);
            }
        }
        if (!waiting.isEmpty()) {
            BUSY.add(this);
        }
    }

    private void finish(Long key, boolean loaded) {
        CompletableFuture<Boolean> found = waiting.remove(key);
        if (found != null) {
            found.complete(loaded);
        }
    }
}
