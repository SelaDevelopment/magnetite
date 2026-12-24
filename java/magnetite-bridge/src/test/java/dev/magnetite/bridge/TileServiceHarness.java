package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.api.Magnetite;
import dev.magnetite.api.threading.ExecutionContext;
import dev.magnetite.api.threading.Lease;
import dev.magnetite.api.threading.PluginMode;
import dev.magnetite.api.threading.ThreadingService;
import dev.magnetite.api.threading.TickPhase;
import dev.magnetite.api.tile.Tile;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.api.tile.TileService;
import dev.magnetite.bridge.api.TileTasks;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Supplier;
import org.bukkit.Bukkit;
import org.bukkit.Location;
import org.bukkit.World;
import org.bukkit.plugin.IllegalPluginAccessException;
import org.bukkit.plugin.Plugin;
import org.bukkit.scheduler.BukkitScheduler;
import org.jspecify.annotations.Nullable;

/** The tile and threading services of the Magnetite API. */
final class TileServiceHarness {

    private final Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
    private final World world = Bukkit.getWorlds().getFirst();
    private final TileService tiles = Magnetite.server().tiles();
    private final ThreadingService threading = Magnetite.server().threading();
    private final List<List<Integer>> asked = new CopyOnWriteArrayList<>();
    private boolean fresh = true;
    // The phase, the network flag, the world and the tile.
    private int[] here = {-1, 0};

    private TileServiceHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        HookEventHarness.withHostCalls(() -> {
            server.run(() -> {
                TileServiceHarness h = new TileServiceHarness();
                FakeRust.tiles = h::answer;
                h.lookups();
                h.otherThreads();
                h.contexts();
                h.leases();
                h.tasks();
                h.tasksThatNeverRun();
                FakeRust.tiles = (world, request) -> null;
                return null;
            });
            return null;
        });
    }

    private byte @Nullable [] answer(int dim, Wire.Reader request) {
        List<Integer> args = new ArrayList<>();
        while (request.hasMore()) {
            args.add(request.i32());
        }
        asked.add(args);
        Wire.Writer out = new Wire.Writer();
        switch (args.getFirst()) {
            case 0 -> {
                // Other threads may touch no world.
                int known = Bukkit.isPrimaryThread() ? here.length : 2;
                for (int i = 0; i < known; i++) {
                    out.i32(here[i]);
                }
            }
            case 1 -> {
            }
            case 2, 3 -> {
                if (!fresh && !Bukkit.isPrimaryThread()) {
                    return null;
                }
                int[] told = args.getFirst() == 2 ? new int[] {1, 16, 7, 2} : new int[] {2, 0, 0, -3, 4};
                for (int value : told) {
                    out.i32(value);
                }
            }
            case 4 -> {
            }
            default -> out.i64(Double.doubleToLongBits(1.25));
        }
        return out.toBytes();
    }

    private void lookups() {
        assertEquals(4, tiles.tileSize());
        assertEquals(2, tiles.haloChunks());
        Tile tile = tiles.tileAt(new Location(world, -0.5, 70, 64));
        assertEquals(new TilePos(-1, 1), tile.pos());
        assertSame(world, tile.world());
        assertEquals(3, tile.color());
        assertEquals(tiles.tile(world, new TilePos(-1, 1)), tile);
        assertTrue(tile.isActive());
        assertEquals(List.of(16, 7, 2), List.of(tile.loadedChunkCount(), tile.entityCount(), tile.playerCount()));
        assertEquals(List.of(2, -1, 1), asked.getLast());
        assertEquals(1.25, tile.msptAverage());
        assertEquals(List.of(new TilePos(0, 0), new TilePos(-3, 4)),
                tiles.activeTiles(world).stream().map(Tile::pos).toList());
        FakeRust.metrics = request -> new Wire.Writer().i32(1).i32(0).i32(3).i32(-4).i64(0).i64(0).i32(1).toBytes();
        assertEquals(List.of(tiles.tile(world, new TilePos(3, -4))), tiles.hottest(5));
        FakeRust.metrics = request -> null;
    }

    // Runs a question on another thread while the Server thread serves.
    private static <T> T elsewhere(Supplier<T> question) throws Exception {
        CompletableFuture<T> other = CompletableFuture.supplyAsync(question);
        long until = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        while (!other.isDone() && System.nanoTime() < until) {
            ServerThread.answer();
            Thread.onSpinWait();
        }
        return other.get(1, TimeUnit.SECONDS);
    }

    private void otherThreads() throws Exception {
        Tile tile = tiles.tile(world, new TilePos(0, 0));
        asked.clear();
        assertEquals(16, elsewhere(tile::loadedChunkCount));
        assertEquals(1, asked.size(), "a fresh copy needs no Server thread");
        fresh = false;
        assertEquals(16, elsewhere(tile::loadedChunkCount));
        assertTrue(asked.contains(List.of(4)), "the Server thread makes a copy for the next questions");
        fresh = true;
        assertFalse(elsewhere(() -> tiles.owns(new Location(world, 0, 0, 0))));
        assertTrue(elsewhere(threading::currentLease).isEmpty());
    }

    private void contexts() throws Exception {
        assertTrue(threading.isServerThread());
        assertSame(Thread.currentThread(), threading.serverThread());
        assertEquals(PluginMode.LEGACY, threading.mode(plugin));
        assertFalse(threading.isParallelSafe(plugin));
        here = new int[] {-1, 0};
        assertTrue(threading.currentPhase().isEmpty());
        assertEquals(ExecutionContext.SERVER_THREAD, threading.context());
        for (TickPhase phase : TickPhase.values()) {
            here = new int[] {phase.index(), 0, 0};
            assertEquals(phase, threading.currentPhase().orElseThrow());
            ExecutionContext context = threading.context();
            assertTrue(context.isServerThread());
            assertEquals(phase == TickPhase.GLOBAL, context == ExecutionContext.GLOBAL_PHASE);
            assertEquals(phase == TickPhase.MAIN_WINDOW, context == ExecutionContext.MAIN_WINDOW);
        }
        assertEquals(ExecutionContext.OTHER, elsewhere(threading::context));
        here = new int[] {6, 1, 0};
        assertEquals(ExecutionContext.NETWORK, elsewhere(threading::context));
        BukkitScheduler scheduler = Bukkit.getScheduler();
        CompletableFuture<ExecutionContext> async = new CompletableFuture<>();
        scheduler.runTaskAsynchronously(plugin, () -> async.complete(threading.context()));
        assertEquals(ExecutionContext.ASYNC, async.get(10, TimeUnit.SECONDS));
    }

    private void leases() {
        here = new int[] {-1, 0};
        assertTrue(threading.currentLease().isEmpty(), "no phase between ticks");
        assertTrue(tiles.owns(new Location(world, 1e6, 0, 0)));
        here = new int[] {6, 0, 0};
        Lease whole = threading.currentLease().orElseThrow();
        assertTrue(whole.isWholeWorld() && whole.isValid() && !whole.isLent());
        assertNull(whole.tile());
        assertTrue(whole.containsChunk(-1_800_000, 1_800_000));
        // An event of a tile borrows the tile and its halo.
        here = new int[] {4, 0, 0, -2, 3};
        long outer = Epoch.enter();
        Lease lent;
        try {
            lent = threading.currentLease().orElseThrow();
            assertTrue(lent.isLent() && lent.isValid() && !lent.isWholeWorld());
            assertEquals(new TilePos(-2, 3), lent.tile());
            assertEquals(TickPhase.ENTITIES, lent.phase());
            assertSame(world, lent.world());
            assertEquals(List.of(-10, -3, 10, 17),
                    List.of(lent.minChunkX(), lent.maxChunkX(), lent.minChunkZ(), lent.maxChunkZ()));
            assertTrue(tiles.owns(new Location(world, -48.5, 0, 160)));
            assertFalse(tiles.owns(new Location(world, -32, 0, 160)));
        } finally {
            Epoch.leave(outer);
        }
        assertFalse(whole.isValid());
        outer = Epoch.enter();
        try {
            assertFalse(lent.isValid(), "the next event has its own lease");
            assertNotEquals(lent, threading.currentLease().orElseThrow());
        } finally {
            Epoch.leave(outer);
        }
    }

    private void tasks() {
        here = new int[] {3, 0, 0};
        Tile tile = tiles.tile(world, new TilePos(5, -1));
        List<String> ran = new ArrayList<>();
        AtomicReference<Lease> kept = new AtomicReference<>();
        asked.clear();
        CompletableFuture<Void> first = tile.execute(plugin, () -> {
            Lease lease = threading.currentLease().orElseThrow();
            kept.set(lease);
            assertEquals(tile.pos(), lease.tile());
            assertEquals(TickPhase.WORLD, lease.phase());
            assertTrue(lease.isValid() && !lease.isLent());
            assertTrue(tiles.owns(new Location(world, 20 * 16, 70, -1)));
            assertFalse(tiles.owns(new Location(world, 0, 70, 0)));
            ran.add("first");
            // A task added by a task waits for the next tick.
            tile.execute(plugin, () -> ran.add("later"));
        });
        CompletableFuture<Void> second = tile.execute(plugin, () -> ran.add("second"));
        CompletableFuture<Void> broken = tile.execute(plugin, () -> {
            throw new IllegalStateException("broken");
        });
        AtomicReference<Throwable> seen = new AtomicReference<>();
        broken.whenComplete((done, error) -> seen.set(error));
        assertEquals(List.of(List.of(1)), asked, "Rust is told once");
        assertFalse(first.isDone());
        Upcalls.runTasks(TileTasks.TICK);
        assertEquals(List.of("first", "second"), ran);
        assertTrue(first.isDone() && second.isDone());
        assertInstanceOf(IllegalStateException.class, seen.get());
        assertFalse(kept.get().isValid());
        assertEquals(2, asked.stream().filter(List.of(1)::equals).count());
        Upcalls.runTasks(TileTasks.TICK);
        assertEquals(List.of("first", "second", "later"), ran);
        Upcalls.runTasks(TileTasks.TICK);
        assertEquals(3, ran.size());
    }

    private void tasksThatNeverRun() {
        Tile tile = tiles.tile(world, new TilePos(0, 0));
        List<String> ran = new ArrayList<>();
        tile.execute(plugin, () -> ran.add("taken back")).cancel(false);
        Upcalls.runTasks(TileTasks.TICK);
        CompletableFuture<Void> gone = tile.execute(plugin, () -> ran.add("released"));
        TileTasks.cancel(plugin);
        assertTrue(gone.isCancelled());
        Upcalls.runTasks(TileTasks.TICK);
        assertEquals(List.of(), ran);
        assertThrows(NullPointerException.class, () -> tile.execute(plugin, null));
        Plugin off = (Plugin) Proxy.newProxyInstance(Plugin.class.getClassLoader(),
                new Class<?>[] {Plugin.class}, (proxy, method, args) -> method.getName().equals("isEnabled") ? false : null);
        assertThrows(IllegalPluginAccessException.class, () -> tile.execute(off, () -> ran.add("off")));
    }
}
