// Magnetite class under the Paper name plugins look up. Not Paper or Mojang code.
package io.papermc.paper.world;

import io.papermc.paper.world.saveddata.PaperLevelOverrides;
import io.papermc.paper.world.saveddata.PaperWorldPDC;
import java.util.UUID;

/** Holds what a plugin gives a level it makes. */
public final class PaperWorldLoader {

    private PaperWorldLoader() {
    }

    /** The name and data of a level. */
    public record LoadedWorldData(String bukkitName, UUID uuid, PaperWorldPDC pdc, PaperLevelOverrides levelOverrides) {
    }
}
