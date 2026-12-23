package dev.magnetite.api.metrics;

import dev.magnetite.api.tile.TilePos;
import java.util.UUID;

/** Cost of one tile over a window. The mean covers the ticks in which the tile ran. */
public record TileTiming(
        UUID worldId,
        TilePos pos,
        MetricsWindow window,
        double meanMillis,
        double maxMillis,
        int activeTicks) {
}
