// Magnetite class under the Paper name plugins look up. Not Paper or Mojang code.
package io.papermc.paper.world.saveddata;

import org.bukkit.craftbukkit.persistence.CraftPersistentDataContainer;

/** The data plugins keep on a world. */
public final class PaperWorldPDC {

    private final CraftPersistentDataContainer data;

    /** Wraps the data of a world. */
    public PaperWorldPDC(CraftPersistentDataContainer data) {
        this.data = data;
    }

    /** Returns the data. */
    public CraftPersistentDataContainer persistentData() {
        return data;
    }
}
