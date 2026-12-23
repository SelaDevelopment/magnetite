// Magnetite class under the Paper name plugins look up. Not Paper or Mojang code.
package io.papermc.paper.world.saveddata;

import dev.magnetite.bridge.vanilla.LiveLevelData;
import org.bukkit.World;

/** The level data of one world. */
public final class PaperLevelOverrides extends LiveLevelData {

    /** Creates the data of a world. */
    public PaperLevelOverrides(World world) {
        super(world);
    }
}
