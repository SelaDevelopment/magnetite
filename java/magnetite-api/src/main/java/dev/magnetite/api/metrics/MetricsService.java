package dev.magnetite.api.metrics;

import dev.magnetite.api.threading.TickPhase;
import java.util.List;
import java.util.Map;
import org.bukkit.plugin.Plugin;

/** Read-only performance metrics. Callable from any thread. Values are as of the last tick. */
public interface MetricsService {

    /** Returns ticks per second. At most 20. */
    double tps(MetricsWindow window);

    /** Returns the whole tick MSPT histogram. */
    TickHistogram tickTimes(MetricsWindow window);

    /** Returns the timing of one phase. */
    PhaseTiming phase(TickPhase phase, MetricsWindow window);

    /** Returns the timings of P0 to P7 as an immutable map in phase order. */
    Map<TickPhase, PhaseTiming> phases(MetricsWindow window);

    /** Returns the most expensive tiles of all worlds. The first question starts to time them. */
    List<TileTiming> tiles(MetricsWindow window, int limit);

    /** Returns the Server thread busy time and handoff counts over the window. */
    ServerThreadLoad serverThread(MetricsWindow window);

    /** Returns the cost of one plugin. The first question starts to time all plugins. */
    PluginTiming plugin(Plugin plugin, MetricsWindow window);

    /** Returns the cost of every enabled plugin. The most expensive one comes first. */
    List<PluginTiming> plugins(MetricsWindow window);
}
