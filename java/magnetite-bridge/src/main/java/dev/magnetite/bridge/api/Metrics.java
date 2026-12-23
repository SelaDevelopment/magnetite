package dev.magnetite.bridge.api;

import dev.magnetite.api.metrics.MetricsService;
import dev.magnetite.api.metrics.MetricsWindow;
import dev.magnetite.api.metrics.PhaseTiming;
import dev.magnetite.api.metrics.PluginTiming;
import dev.magnetite.api.metrics.ServerThreadLoad;
import dev.magnetite.api.metrics.TickHistogram;
import dev.magnetite.api.metrics.TileTiming;
import dev.magnetite.api.threading.TickPhase;
import dev.magnetite.api.tile.TilePos;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.EnumMap;
import java.util.List;
import java.util.Map;
import java.util.function.IntFunction;
import org.bukkit.Bukkit;
import org.bukkit.World;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** The metrics service over the times Rust keeps. */
final class Metrics implements MetricsService {

    /** The host call of the metrics service. */
    static final int CALL = 170;

    private static final int TICKS = 0;
    private static final int PHASES = 1;
    private static final int TILES = 2;
    private static final int SERVER_THREAD = 3;
    private static final int TICK_TIMES = 4;

    private final IntFunction<@Nullable World> worlds;

    Metrics(IntFunction<@Nullable World> worlds) {
        this.worlds = worlds;
    }

    private static Wire.Reader ask(int what, MetricsWindow window, int... more) {
        Wire.Writer out = new Wire.Writer().i32(what).i32(window.ticks());
        for (int value : more) {
            out.i32(value);
        }
        HostCall.Result r = HostCall.ask(CALL, 0, out.toBytes());
        if (!r.ok()) {
            throw new IllegalStateException("The server gave no metrics");
        }
        return r.reader();
    }

    private static double number(Wire.Reader in) {
        return Double.longBitsToDouble(in.i64());
    }

    @Override
    public double tps(MetricsWindow window) {
        return number(ask(TICKS, window));
    }

    @Override
    public TickHistogram tickTimes(MetricsWindow window) {
        Wire.Reader in = ask(TICK_TIMES, window);
        float[] times = new float[in.i32()];
        for (int i = 0; i < times.length; i++) {
            times[i] = Float.intBitsToFloat(in.i32());
        }
        return new TickTimes(window, times);
    }

    @Override
    public PhaseTiming phase(TickPhase phase, MetricsWindow window) {
        return phases(window).get(phase);
    }

    @Override
    public Map<TickPhase, PhaseTiming> phases(MetricsWindow window) {
        Wire.Reader in = ask(PHASES, window);
        Map<TickPhase, PhaseTiming> out = new EnumMap<>(TickPhase.class);
        for (TickPhase phase : TickPhase.values()) {
            out.put(phase, new PhaseTiming(phase, window, number(in), number(in), number(in)));
        }
        return Collections.unmodifiableMap(out);
    }

    @Override
    public List<TileTiming> tiles(MetricsWindow window, int limit) {
        if (limit < 0) {
            throw new IllegalArgumentException("A limit is not below zero");
        }
        Wire.Reader in = ask(TILES, window, limit);
        List<TileTiming> out = new ArrayList<>();
        for (int left = in.i32(); left > 0; left--) {
            World world = worlds.apply(in.i32());
            TilePos tile = new TilePos(in.i32(), in.i32());
            double mean = number(in);
            double max = number(in);
            int ticks = in.i32();
            // A world can close while the answer is on its way.
            if (world != null) {
                out.add(new TileTiming(world.getUID(), tile, window, mean, max, ticks));
            }
        }
        return List.copyOf(out);
    }

    @Override
    public ServerThreadLoad serverThread(MetricsWindow window) {
        Wire.Reader in = ask(SERVER_THREAD, window);
        double[] plugins = PluginCosts.total(window);
        return new ServerThreadLoad(window, number(in), plugins[0], plugins[1], number(in), number(in));
    }

    @Override
    public PluginTiming plugin(Plugin plugin, MetricsWindow window) {
        return PluginCosts.of(plugin.getName(), window);
    }

    @Override
    public List<PluginTiming> plugins(MetricsWindow window) {
        List<PluginTiming> out = new ArrayList<>();
        for (Plugin plugin : Bukkit.getPluginManager().getPlugins()) {
            if (plugin.isEnabled()) {
                out.add(plugin(plugin, window));
            }
        }
        Comparator<PluginTiming> cost =
                Comparator.comparingDouble(p -> p.serverThreadMillis() + p.workerMillis());
        out.sort(cost.reversed());
        return List.copyOf(out);
    }
}
