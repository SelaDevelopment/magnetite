package dev.magnetite.bridge;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.magnetite.api.Magnetite;
import dev.magnetite.api.metrics.MetricsService;
import dev.magnetite.api.metrics.MetricsWindow;
import dev.magnetite.api.metrics.PhaseTiming;
import dev.magnetite.api.metrics.PluginTiming;
import dev.magnetite.api.metrics.ServerThreadLoad;
import dev.magnetite.api.metrics.TickHistogram;
import dev.magnetite.api.metrics.TileTiming;
import dev.magnetite.api.threading.TickPhase;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.api.PluginCosts;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.event.EventPriority;
import org.bukkit.event.HandlerList;
import org.bukkit.event.Listener;
import org.bukkit.event.server.BroadcastMessageEvent;
import org.bukkit.event.server.ServerLoadEvent;
import org.bukkit.plugin.Plugin;

/** The metrics service of the Magnetite API. */
final class MetricsServiceHarness {

    private static final MetricsWindow WINDOW = MetricsWindow.SECONDS_10;

    private final Plugin plugin = Bukkit.getPluginManager().getPlugin("AdapterBase");
    private final MetricsService metrics = Magnetite.server().metrics();
    private final List<List<Integer>> asked = new ArrayList<>();

    private MetricsServiceHarness() {
    }

    static void run(HookEventHarness.OnServer server) throws Exception {
        HookEventHarness.withHostCalls(() -> {
            server.run(() -> {
                MetricsServiceHarness h = new MetricsServiceHarness();
                FakeRust.metrics = h::answer;
                h.ticks();
                h.phases();
                h.tiles();
                h.plugins();
                FakeRust.metrics = request -> null;
                assertThrows(IllegalStateException.class, () -> h.metrics.tps(WINDOW));
                return null;
            });
            return null;
        });
    }

    private static Wire.Writer numbers(double... values) {
        Wire.Writer out = new Wire.Writer();
        for (double v : values) {
            out.i64(Double.doubleToLongBits(v));
        }
        return out;
    }

    private byte[] answer(Wire.Reader request) {
        int what = request.i32();
        List<Integer> args = new ArrayList<>(List.of(what, request.i32()));
        while (request.hasMore()) {
            args.add(request.i32());
        }
        asked.add(args);
        return switch (what) {
            case 0 -> numbers(19.5).toBytes();
            case 4 -> new Wire.Writer().i32(4).f32(3).f32(0.2f).f32(60).f32(2).toBytes();
            case 1 -> {
                double[] all = new double[24];
                for (int i = 0; i < all.length; i++) {
                    all[i] = i;
                }
                yield numbers(all).toBytes();
            }
            case 2 -> new Wire.Writer().i32(2)
                    .i32(0).i32(3).i32(-4).raw(numbers(1.5, 9).toBytes()).i32(42)
                    .i32(99).i32(0).i32(0).raw(numbers(1, 1).toBytes()).i32(1).toBytes();
            default -> numbers(12, 3, 250).toBytes();
        };
    }

    private void ticks() {
        assertEquals(19.5, metrics.tps(WINDOW));
        assertEquals(200, asked.getLast().get(1), "the window goes along as ticks");
        TickHistogram ticks = metrics.tickTimes(WINDOW);
        assertEquals(4, ticks.sampleCount());
        assertEquals(65.2 / 4, ticks.meanMillis(), 1e-6);
        assertEquals(0.2f, ticks.minMillis());
        assertEquals(60, ticks.maxMillis());
        assertEquals(2, ticks.percentileMillis(50));
        assertEquals(60, ticks.percentileMillis(99));
        assertThrows(IllegalArgumentException.class, () -> ticks.percentileMillis(100.5));
        assertThrows(IllegalArgumentException.class, () -> ticks.percentileMillis(Double.NaN));
        List<TickHistogram.Bucket> buckets = ticks.buckets();
        assertEquals(new TickHistogram.Bucket(0.25, 1), buckets.getFirst());
        assertEquals(new TickHistogram.Bucket(2, 1), buckets.get(3));
        assertEquals(new TickHistogram.Bucket(64, 1), buckets.getLast());
        assertEquals(4, buckets.stream().mapToLong(TickHistogram.Bucket::count).sum());
    }

    private void phases() {
        Map<TickPhase, PhaseTiming> phases = metrics.phases(WINDOW);
        assertEquals(List.of(TickPhase.values()), List.copyOf(phases.keySet()));
        PhaseTiming world = metrics.phase(TickPhase.WORLD, WINDOW);
        assertEquals(new PhaseTiming(TickPhase.WORLD, WINDOW, 9, 10, 11), world);
        assertEquals(11.0 / 9, world.parallelism());
        assertThrows(UnsupportedOperationException.class, phases::clear);
    }

    private void tiles() {
        TileTiming tile = new TileTiming(Bukkit.getWorlds().getFirst().getUID(), new TilePos(3, -4), WINDOW, 1.5, 9, 42);
        assertEquals(List.of(tile), metrics.tiles(WINDOW, 5), "a closed world is left out");
        assertEquals(List.of(2, 200, 5), asked.getLast());
        assertThrows(IllegalArgumentException.class, () -> metrics.tiles(WINDOW, -1));
    }

    private static void nap(int millis) {
        long until = System.nanoTime() + TimeUnit.MILLISECONDS.toNanos(millis);
        while (System.nanoTime() < until) {
            Thread.onSpinWait();
        }
    }

    // A listener that calls another event does not pay for its listeners.
    private void plugins() throws Exception {
        Listener owner = new Listener() { };
        assertEquals(0, metrics.plugin(plugin, WINDOW).eventCalls());
        Bukkit.getPluginManager().registerEvent(ServerLoadEvent.class, owner, EventPriority.NORMAL, (l, event) -> {
            nap(4);
            Bukkit.getPluginManager().callEvent(new BroadcastMessageEvent(false, Component.empty(), Set.of()));
        }, plugin);
        Bukkit.getPluginManager().registerEvent(BroadcastMessageEvent.class, owner, EventPriority.NORMAL,
                (l, event) -> nap(8), plugin);
        long start = System.nanoTime();
        double whole;
        try {
            Bukkit.getPluginManager().callEvent(new ServerLoadEvent(ServerLoadEvent.LoadType.RELOAD));
            whole = (System.nanoTime() - start) / 1e6;
        } finally {
            HandlerList.unregisterAll(owner);
        }
        PluginCosts.Span task = PluginCosts.begin(plugin.getName(), PluginCosts.Kind.TASK);
        nap(2);
        PluginCosts.end(task);
        CompletableFuture.runAsync(() -> {
            PluginCosts.Span worker = PluginCosts.begin(plugin.getName(), PluginCosts.Kind.TASK);
            nap(3);
            PluginCosts.end(worker);
        }).get(10, TimeUnit.SECONDS);
        assertEquals(0, metrics.plugin(plugin, WINDOW).eventCalls(), "the tick is not over");
        PluginCosts.roll();
        PluginCosts.roll();
        PluginTiming cost = metrics.plugin(plugin, WINDOW);
        assertEquals(2, cost.eventCalls());
        assertEquals(2, cost.taskRuns());
        // Two ticks share the times.
        assertTrue(cost.eventMillis() >= 6 && cost.eventMillis() <= whole / 2, "nested time counts once " + cost);
        assertTrue(cost.taskMillis() >= 1 && cost.workerMillis() >= 1.5, cost.toString());
        assertEquals(cost.eventMillis() + cost.taskMillis(), cost.serverThreadMillis(), 1e-9);
        assertEquals(plugin.getName(), metrics.plugins(WINDOW).getFirst().plugin());
        ServerThreadLoad load = metrics.serverThread(WINDOW);
        assertEquals(12, load.busyMillis());
        assertEquals(3, load.handoffsPerTick());
        assertEquals(250, load.meanHandoffMicros());
        assertTrue(load.eventMillis() >= cost.eventMillis());
    }
}
