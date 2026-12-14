package dev.magnetite.bridge.tile;

/** The live actions of block entities in the order Rust numbers them. */
enum TileAction {
    /** Rings a bell, with the face or minus one. */
    BELL,
    /** Ticks a bell has shaken, minus one at rest. */
    BELL_TICKS,
    /** Opens or closes a lid. */
    LID,
    /** Whether a plugin holds the lid open. */
    LID_OPEN,
    /** Starts, stops, ejects or inserts the disc again. */
    SONG,
    /** Whether a song plays. */
    SONG_PLAYS,
    /** Dispenses, or drops with one. */
    DISPENSE,
    /** Lets all bees out. */
    HIVE_EMPTY,
    /** Whether smoke calms the bees. */
    HIVE_SEDATED,
    /** Blooms a catalyst. */
    BLOOM,
    /** Lets a shrieker answer a player. */
    SHRIEK,
    /** Ties a creaking to a heart. */
    HEART_BIND,
    /** Spawns the creaking of a heart. */
    HEART_SPAWN,
    /** Spreads resin around a heart. */
    HEART_RESIN,
    /** Wobbles a pot. */
    WOBBLE,
    /** Pulses a lectern whose page turned. */
    PAGE,
    /** Who may edit a sign. */
    EDITOR,
    /** Sets who may edit a sign. */
    EDITOR_SET,
    /** Reads a trial spawner config of the registry. */
    TRIAL_CONFIG
}
