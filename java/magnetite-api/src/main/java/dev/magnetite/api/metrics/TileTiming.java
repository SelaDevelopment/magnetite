package dev.magnetite.api.metrics;

import dev.magnetite.api.tile.TilePos;
import java.util.UUID;

/** Cost of one tile over a window, summed over P2 to P4. */
public record TileTiming(
        UUID worldId,
        TilePos pos,
        MetricsWindow window,
        double meanMillis,
        double maxMillis,
        int activeTicks,
        int quarantinedTicks) {
}
