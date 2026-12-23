package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.api.Magnetite;
import dev.magnetite.api.snapshot.ChunkSnapshotView;
import dev.magnetite.api.snapshot.EntitySnapshot;
import dev.magnetite.api.snapshot.PlayerSnapshot;
import dev.magnetite.api.snapshot.SnapshotRequest;
import dev.magnetite.api.snapshot.SnapshotService;
import dev.magnetite.api.snapshot.WorldSnapshot;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.api.Snapshots;
import dev.magnetite.bridge.world.StateBlockData;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.TimeUnit;
import org.bukkit.Bukkit;
import org.bukkit.GameMode;
import org.bukkit.Location;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.entity.EntityType;
import org.bukkit.util.BoundingBox;
import org.bukkit.util.Vector;
import org.jspecify.annotations.Nullable;

/** The snapshot service of the Magnetite API. */
final class SnapshotServiceHarness {

    private static final UUID PIG = new UUID(1, 2);
    private static final UUID STEVE = new UUID(3, 4);
    private static final int SECTIONS = 2;

    private final World world = Bukkit.getWorlds().getFirst();
    private final SnapshotService snapshots = Magnetite.server().snapshots();
    private final int stone = StateBlockData.stateOf(Material.STONE.createBlockData());
    private final List<List<Integer>> asked = new CopyOnWriteArrayList<>();
    private final List<Long> ids = new CopyOnWriteArrayList<>();
    private final List<Long> dropped = new CopyOnWriteArrayList<>();
    private boolean fresh = true;
    private boolean open = true;

    private SnapshotServiceHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        HookEventHarness.withHostCalls(() -> {
            server.run(() -> {
                SnapshotServiceHarness h = new SnapshotServiceHarness();
                FakeRust.snapshots = h::answer;
                h.entities();
                h.firstQuestion();
                h.capture();
                h.closedWorld();
                FakeRust.snapshots = (world, request) -> null;
                return null;
            });
            return null;
        });
    }

    private static Wire.Writer numbers(Wire.Writer out, double... values) {
        for (double v : values) {
            out.i64(Double.doubleToLongBits(v));
        }
        return out;
    }

    private static Wire.Writer pig(Wire.Writer out) {
        out.i32(12).i64(1).i64(2).text("minecraft:pig").i32(0);
        return numbers(numbers(out, -70.5, 64, 3.25, 0.1, 0, -0.2).f32(90).f32(-10), 7.5).i32(1 | 8);
    }

    private static Wire.Writer steve(Wire.Writer out) {
        out.i32(13).i64(3).i64(4).text("minecraft:player").i32(0);
        numbers(numbers(out, 1, 70, 1, 0, 0, 0).f32(0).f32(0), 20).i32(2 | 4 | 16);
        return out.text("Steve").i32(1).i32(45).i32(18).i32(1).i32(3).i32(9);
    }

    // One section of stone with a block of air and one empty section.
    private byte[] chunk() {
        long[] words = new long[256];
        words[0] = 0x10;
        Wire.Writer out = new Wire.Writer().i32(-5).i32(6).i32(SECTIONS);
        out.i32(4).i32(2).i32(stone).i32(0).i32(words.length);
        for (long word : words) {
            out.i64(word);
        }
        out.i32(0).i32(1).i32(0).i32(0);
        byte[] uneven = new byte[2048];
        uneven[0] = 0x73;
        out.bytes(uneven).bytes(new byte[] {0}).bytes(new byte[] {(byte) 0xFF}).bytes(new byte[] {0x11});
        for (int i = 0; i < 256; i++) {
            out.i32(16);
        }
        return out.i32(-64).i32(SECTIONS * 16).i32(1).i32(SECTIONS * 4096).i32(0).toBytes();
    }

    private byte @Nullable [] answer(int dim, Wire.Reader request) {
        int what = request.i32();
        return switch (what) {
            case 0 -> new Wire.Writer().i64(99).toBytes();
            case 1 -> {
                boolean pig = request.i64() == PIG.getMostSignificantBits();
                boolean known = pig || request.i64() == STEVE.getLeastSignificantBits();
                Wire.Writer out = new Wire.Writer().i64(99).i32(known ? 1 : 0);
                yield (known ? pig ? pig(out) : steve(out) : out).toBytes();
            }
            case 2 -> !fresh && !Bukkit.isPrimaryThread() ? null
                    : steve(new Wire.Writer().i64(99).i32(1)).toBytes();
            case 3 -> {
                ids.add(request.i64());
                List<Integer> rest = new ArrayList<>();
                while (request.hasMore()) {
                    rest.add(request.i32());
                }
                asked.add(rest);
                yield new byte[0];
            }
            case 4 -> {
                Wire.Writer out = new Wire.Writer().i32(ids.size());
                ids.forEach(out::i64);
                ids.clear();
                yield out.toBytes();
            }
            case 5 -> steve(pig(new Wire.Writer().i32(open ? 1 : 0).i64(100).i64(30_000).i64(1).i32(1).i32(2)))
                    .toBytes();
            case 6 -> chunk();
            default -> {
                dropped.add(request.i64());
                yield new byte[0];
            }
        };
    }

    private void entities() {
        assertEquals(99, snapshots.publishedTick());
        EntitySnapshot pig = snapshots.entity(PIG).orElseThrow();
        assertEquals(99, pig.tick());
        assertEquals(12, pig.entityId());
        assertEquals(EntityType.PIG, pig.type());
        assertEquals(world.getUID(), pig.worldId());
        assertEquals(new Location(world, -70.5, 64, 3.25, 90, -10), pig.toLocation(world));
        assertEquals(new Vector(0.1, 0, -0.2), pig.velocity());
        assertEquals(new TilePos(-2, 0), pig.tile());
        assertEquals(7.5, pig.health().orElseThrow());
        assertTrue(pig.isOnGround() && pig.isInvisible());
        assertFalse(pig.isSneaking() || pig.isSprinting());
        assertTrue(snapshots.player(PIG).isEmpty(), "a pig is no player");
        assertTrue(snapshots.entity(new UUID(5, 5)).isEmpty());
        PlayerSnapshot steve = snapshots.player(STEVE).orElseThrow();
        assertEquals("Steve", steve.name());
        assertEquals(GameMode.CREATIVE, steve.gameMode());
        assertEquals(List.of(45, 18, 3, 9),
                List.of(steve.ping(), steve.foodLevel(), steve.heldItemSlot(), steve.viewDistance()));
        assertTrue(steve.isFlying() && steve.isSneaking() && steve.isSprinting());
        assertEquals(List.of(steve), snapshots.players());
    }

    // Before the first publish the Server thread answers for the others.
    private void firstQuestion() throws Exception {
        fresh = false;
        CompletableFuture<List<PlayerSnapshot>> other = CompletableFuture.supplyAsync(snapshots::players);
        long until = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        while (!other.isDone() && System.nanoTime() < until) {
            ServerThread.answer();
            Thread.onSpinWait();
        }
        assertEquals(1, other.get(1, TimeUnit.SECONDS).size());
        fresh = true;
    }

    private void capture() throws Exception {
        SnapshotRequest request = snapshots.request(world).chunk(-5, 6).chunks(0, 1, 2, 3);
        assertThrows(IllegalArgumentException.class, () -> request.chunks(3, 0, 2, 0));
        CompletableFuture<WorldSnapshot> future = request.submit();
        assertEquals(List.of(1, 2, -5, 6, -5, 6, 0, 1, 2, 3), asked.getLast());
        assertThrows(IllegalStateException.class, request::submit);
        assertThrows(IllegalStateException.class, () -> request.entities(false));
        long id = ids.getFirst();
        Snapshots.poll();
        WorldSnapshot snap = future.get(10, TimeUnit.SECONDS);
        assertEquals(List.of(id), dropped);
        assertEquals(100, snap.tick());
        assertEquals(world.getUID(), snap.worldId());
        assertEquals(world.getName(), snap.worldName());
        assertEquals(30_000, snap.fullTime());
        assertEquals(6_000, snap.time());
        assertTrue(snap.hasStorm());
        assertFalse(snap.isThundering());
        assertEquals(2, snap.entities().size());
        assertEquals(List.of("Steve"), snap.players().stream().map(PlayerSnapshot::name).toList());
        assertEquals(12, snap.entity(PIG).orElseThrow().entityId());
        assertInstanceOf(PlayerSnapshot.class, snap.entity(STEVE).orElseThrow());
        assertEquals(1, snap.entitiesIn(new BoundingBox(-80, 0, 0, -60, 100, 10)).size());
        assertEquals(1, snap.chunks().size());
        assertTrue(snap.chunk(0, 1).isEmpty());
        chunk(snap.chunk(-5, 6).orElseThrow());
        CompletableFuture<Boolean> onServer = snapshots.request(world).entities(false).submit()
                .thenApply(done -> Bukkit.isPrimaryThread());
        assertEquals(List.of(0, 0), asked.getLast());
        Snapshots.poll();
        assertFalse(onServer.get(10, TimeUnit.SECONDS));
    }

    private void chunk(ChunkSnapshotView chunk) {
        assertEquals(100, chunk.tick());
        assertEquals(world.getUID(), chunk.worldId());
        assertEquals(List.of(-64, -32), List.of(chunk.minHeight(), chunk.maxHeight()));
        assertEquals(List.of(-5, 6), List.of(chunk.getX(), chunk.getZ()));
        assertEquals(30_000, chunk.getCaptureFullTime());
        assertEquals(Material.STONE, chunk.getBlockType(0, -64, 0));
        assertEquals(Material.AIR, chunk.getBlockType(1, -64, 0));
        assertEquals(Material.STONE, chunk.getBlockType(15, -49, 15));
        assertEquals(Material.AIR, chunk.getBlockType(0, -48, 0));
        assertFalse(chunk.isSectionEmpty(0));
        assertTrue(chunk.isSectionEmpty(1));
        assertTrue(chunk.contains(Material.STONE.createBlockData()));
        assertEquals(List.of(3, 7, 0), List.of(chunk.getBlockSkyLight(0, -64, 0), chunk.getBlockSkyLight(1, -64, 0),
                chunk.getBlockEmittedLight(0, -64, 0)));
        assertEquals(List.of(15, 1), List.of(chunk.getBlockSkyLight(9, -40, 9), chunk.getBlockEmittedLight(9, -40, 9)));
        assertEquals(-49, chunk.getHighestBlockYAt(3, 3));
        assertThrows(IllegalArgumentException.class, () -> chunk.getBlockType(0, -32, 0));
    }

    private void closedWorld() {
        open = false;
        CompletableFuture<WorldSnapshot> future = snapshots.capture(world);
        Snapshots.poll();
        ExecutionException e = assertThrows(ExecutionException.class, () -> future.get(10, TimeUnit.SECONDS));
        assertInstanceOf(IllegalStateException.class, e.getCause());
        open = true;
    }
}
