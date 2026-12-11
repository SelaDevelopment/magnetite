package dev.magnetite.api.snapshot;

import org.bukkit.GameMode;

/** A player's published fields as of one tick. Immutable. */
public interface PlayerSnapshot extends EntitySnapshot {

    /** Returns the account name, at most 16 characters. */
    String name();

    /** Returns the game mode, never null. */
    GameMode gameMode();

    /** Returns the latency estimate in milliseconds. */
    int ping();

    /** Returns the food level from 0 to 20. */
    int foodLevel();

    /** Tells whether the player was flying. */
    boolean isFlying();

    /** Returns the selected hotbar slot from 0 to 8. */
    int heldItemSlot();

    /** Returns the effective view distance in chunks. */
    int viewDistance();
}
