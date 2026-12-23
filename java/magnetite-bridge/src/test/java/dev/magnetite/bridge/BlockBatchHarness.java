package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.api.Magnetite;
import dev.magnetite.api.block.BatchResult;
import dev.magnetite.api.block.BlockBatch;
import dev.magnetite.api.block.LightingMode;
import dev.magnetite.bridge.api.BlockBatches;
import dev.magnetite.bridge.world.StateBlockData;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CompletableFuture;
import org.bukkit.Bukkit;
import org.bukkit.Material;
import org.bukkit.World;
import org.bukkit.block.data.BlockData;
import org.jspecify.annotations.Nullable;

/** The block batches of the Magnetite API. */
final class BlockBatchHarness {

    private final World world = Bukkit.getWorlds().getFirst();
    private final BlockData stone = Material.STONE.createBlockData();
    private final int state = StateBlockData.stateOf(stone);
    private final List<List<Integer>> sent = new ArrayList<>();
    private final List<Long> ids = new ArrayList<>();
    private boolean closed;
    private int finished;

    private BlockBatchHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        HookEventHarness.withHostCalls(() -> {
            server.run(() -> {
                BlockBatchHarness h = new BlockBatchHarness();
                FakeRust.batches = h::answer;
                h.writes();
                h.results();
                h.limits();
                FakeRust.batches = (world, request) -> null;
                return null;
            });
            return null;
        });
    }

    private byte @Nullable [] answer(int world, Wire.Reader request) {
        if (request.i32() == 1) {
            Wire.Writer out = new Wire.Writer().i32(finished);
            for (; finished > 0; finished--) {
                out.i64(ids.removeFirst()).i64(40).i32(2).i64(10).i64(6).i64(1).i64(5000);
            }
            return out.toBytes();
        }
        if (closed) {
            return null;
        }
        ids.add(request.i64());
        List<Integer> ints = new ArrayList<>(List.of(world));
        while (request.hasMore()) {
            ints.add(request.i32());
        }
        sent.add(ints);
        return new byte[0];
    }

    private BlockBatch batch() {
        return Magnetite.server().blockBatch(world);
    }

    private void writes() {
        BlockBatch batch = batch().set(1, 64, -3, stone).fill(9, 70, 0, 0, 61, -9, stone)
                .physics(true).lighting(LightingMode.NONE);
        assertSame(world, batch.world());
        assertEquals(1001, batch.size());
        batch.apply();
        assertEquals(List.of(0, 1, 2, state, 1, 64, -3, ~state, 9, 70, 0, 0, 61, -9), sent.getLast());
        assertThrows(IllegalStateException.class, batch::apply);
        assertThrows(IllegalStateException.class, () -> batch.set(0, 0, 0, stone));
        batch().apply();
        assertEquals(List.of(0, 0, 1), sent.getLast(), "without updates and with the light later");
        // Many writes in one batch keep their order.
        BlockBatch large = batch();
        for (int i = 0; i < 1000; i++) {
            large.set(i, 64, 0, stone);
        }
        large.apply();
        assertEquals(4003, sent.getLast().size());
        assertEquals(List.of(state, 999, 64, 0), sent.getLast().subList(3999, 4003));
    }

    private void results() {
        CompletableFuture<BatchResult> last = batch().set(0, 64, 0, stone).apply();
        List<Boolean> onServer = new ArrayList<>();
        last.thenAccept(result -> onServer.add(Bukkit.isPrimaryThread()));
        finished = 3;
        BlockBatches.poll();
        assertFalse(last.isDone(), "three batches came before");
        finished = 1;
        BlockBatches.poll();
        assertEquals(new BatchResult(40, 2, 10, 6, 1, 5000), last.join());
        assertEquals(3, last.join().unchanged());
        assertEquals(List.of(true), onServer);
    }

    private void limits() {
        BlockBatch batch = batch();
        assertThrows(IllegalArgumentException.class, () -> batch.set(0, world.getMaxHeight(), 0, stone));
        assertThrows(IllegalArgumentException.class, () -> batch.set(0, world.getMinHeight() - 1, 0, stone));
        assertThrows(IllegalArgumentException.class, () -> batch.set(30_000_001, 64, 0, stone));
        assertThrows(IllegalArgumentException.class, () -> batch.fill(0, 64, 0, 0, 64, Integer.MIN_VALUE, stone));
        assertEquals(0, batch.size());
        closed = true;
        assertThrows(IllegalStateException.class, batch::apply);
        assertTrue(ids.isEmpty());
    }
}
