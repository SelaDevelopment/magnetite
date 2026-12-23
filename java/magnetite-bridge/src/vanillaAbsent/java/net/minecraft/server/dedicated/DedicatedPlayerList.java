// Empty marker under the Minecraft name. Not Mojang code.
package net.minecraft.server.dedicated;

import net.minecraft.server.players.PlayerList;

/** Stands in for the player list type of this server. */
public abstract class DedicatedPlayerList extends PlayerList {

    /** Never runs. */
    protected DedicatedPlayerList() {
    }
}
