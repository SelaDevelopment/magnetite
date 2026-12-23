package dev.magnetite.bridge.api;

import dev.magnetite.api.snapshot.EntitySnapshot;
import dev.magnetite.api.snapshot.PlayerSnapshot;
import dev.magnetite.api.snapshot.SnapshotRequest;
import dev.magnetite.api.snapshot.SnapshotService;
import dev.magnetite.api.snapshot.WorldSnapshot;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.ServerThread;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.world.MagnetiteWorld;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executor;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.IntFunction;
import org.bukkit.World;
import org.bukkit.entity.Entity;
import org.jspecify.annotations.Nullable;

/** The snapshot service over what Rust publishes at the end of each tick. */
public final class Snapshots implements SnapshotService {

    /** The host call of the snapshot service. */
    static final int CALL = 172;

    private static final int TICK = 0;
    private static final int ENTITY = 1;
    private static final int PLAYERS = 2;
    private static final int SUBMIT = 3;
    private static final int DONE = 4;
    private static final int WORLD = 5;
    private static final int CHUNK = 6;
    private static final int DROP = 7;

    // Rust answers this when only the Server thread can look.
    private static final int NOT_NOW = -2;
    // Room for the answers about a whole world or a chunk.
    private static final int LARGE = 1 << 18;

    private static final AtomicLong IDS = new AtomicLong();
    private static final Map<Long, Waiting> WAITING = new ConcurrentHashMap<>();

    private record Waiting(MagnetiteWorld world, Executor pool, CompletableFuture<WorldSnapshot> future) {
    }

    private final IntFunction<@Nullable World> worlds;
    private final Executor pool;

    Snapshots(IntFunction<@Nullable World> worlds, Executor pool) {
        this.worlds = worlds;
        this.pool = pool;
    }

    private static Wire.Writer head(int what, long id) {
        return new Wire.Writer().i32(what).i64(id);
    }

    // The first question has to look at the live server.
    private static Wire.Reader read(Wire.Writer question) {
        byte[] bytes = question.toBytes();
        HostCall.Result r = HostCall.ask(CALL, 0, bytes);
        if (r.code() == NOT_NOW && !ServerThread.isCurrent()) {
            r = ServerThread.ask(() -> HostCall.ask(CALL, 0, bytes));
        }
        if (!r.ok()) {
            throw new IllegalStateException("The server gave no snapshot");
        }
        return r.reader();
    }

    private List<EntitySnapshot> entities(Wire.Writer question) {
        Wire.Reader in = read(question);
        long tick = in.i64();
        List<EntitySnapshot> out = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            EntitySnapshot entity = EntityCopy.read(tick, worlds, in);
            if (entity != null) {
                out.add(entity);
            }
        }
        return out;
    }

    @Override
    public long publishedTick() {
        return read(new Wire.Writer().i32(TICK)).i64();
    }

    @Override
    public Optional<EntitySnapshot> entity(Entity entity) {
        return entity(entity.getUniqueId());
    }

    @Override
    public Optional<EntitySnapshot> entity(UUID uniqueId) {
        Wire.Writer question = head(ENTITY, uniqueId.getMostSignificantBits()).i64(uniqueId.getLeastSignificantBits());
        return entities(question).stream().findFirst();
    }

    @Override
    public Optional<PlayerSnapshot> player(UUID uniqueId) {
        return entity(uniqueId).filter(PlayerSnapshot.class::isInstance).map(PlayerSnapshot.class::cast);
    }

    @Override
    public List<PlayerSnapshot> players() {
        return entities(new Wire.Writer().i32(PLAYERS)).stream().map(PlayerSnapshot.class::cast).toList();
    }

    @Override
    public SnapshotRequest request(World world) {
        if (!(world instanceof MagnetiteWorld known)) {
            throw new IllegalArgumentException("Not a world of this server");
        }
        return new Capture(known);
    }

    /** What a plugin wants to know about a world. */
    private final class Capture implements SnapshotRequest {
        private final MagnetiteWorld world;
        private final List<int[]> chunks = new ArrayList<>();
        private boolean entities = true;
        private boolean sent;

        Capture(MagnetiteWorld world) {
            this.world = world;
        }

        private void open() {
            if (sent) {
                throw new IllegalStateException("The snapshot request was already submitted");
            }
        }

        @Override
        public SnapshotRequest entities(boolean include) {
            open();
            entities = include;
            return this;
        }

        @Override
        public SnapshotRequest chunk(int chunkX, int chunkZ) {
            return chunks(chunkX, chunkZ, chunkX, chunkZ);
        }

        @Override
        public SnapshotRequest chunks(int minChunkX, int minChunkZ, int maxChunkX, int maxChunkZ) {
            open();
            if (minChunkX > maxChunkX || minChunkZ > maxChunkZ) {
                throw new IllegalArgumentException("The first corner of the chunks lies behind the second one");
            }
            chunks.add(new int[] {minChunkX, minChunkZ, maxChunkX, maxChunkZ});
            return this;
        }

        @Override
        public CompletableFuture<WorldSnapshot> submit() {
            open();
            sent = true;
            long id = IDS.incrementAndGet();
            Wire.Writer out = head(SUBMIT, id).i32(entities ? 1 : 0).i32(chunks.size());
            for (int[] corners : chunks) {
                for (int corner : corners) {
                    out.i32(corner);
                }
            }
            CompletableFuture<WorldSnapshot> future = new CompletableFuture<>();
            WAITING.put(id, new Waiting(world, pool, future));
            if (!HostCall.ask(CALL, world.rustId(), out.toBytes()).ok()) {
                WAITING.remove(id);
                throw new IllegalStateException("The world " + world.getName() + " is closed");
            }
            return future;
        }
    }

    /** Hands finished captures to the async pool. Server thread only. */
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
                long id = in.i64();
                Waiting waiting = WAITING.remove(id);
                if (waiting != null) {
                    hand(id, waiting);
                }
            }
        } while (count > 0);
    }

    private static void hand(long id, Waiting waiting) {
        try {
            waiting.pool().execute(() -> finish(id, waiting));
        } catch (RejectedExecutionException e) {
            // The server stops and nobody can wait for the copy any more.
            waiting.future().completeExceptionally(e);
        }
    }

    // Reads a capture on the async pool.
    private static void finish(long id, Waiting waiting) {
        WorldSnapshot world;
        try {
            Wire.Reader in = part(head(WORLD, id));
            if (in.i32() == 0) {
                throw new IllegalStateException("The world " + waiting.world().getName() + " is closed");
            }
            world = new WorldCopy(waiting.world(), in, index -> part(head(CHUNK, id).i32(index)));
        } catch (RuntimeException | LinkageError e) {
            waiting.future().completeExceptionally(e);
            return;
        } finally {
            HostCall.ask(CALL, 0, head(DROP, id).toBytes());
        }
        waiting.future().complete(world);
    }

    private static Wire.Reader part(Wire.Writer question) {
        HostCall.Result r = HostCall.ask(CALL, 0, question.toBytes(), LARGE);
        if (!r.ok()) {
            throw new IllegalStateException("The server gave no snapshot");
        }
        return r.reader();
    }
}
