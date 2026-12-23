package dev.magnetite.api.block;

/** When a block batch relights the blocks it changed. */
public enum LightingMode {
    /** Relight together with the blocks. The slowest way but clients never see old light. */
    IMMEDIATE,
    /** Relight a small batch at once and a large one chunk by chunk over the next ticks. Default. */
    DEFERRED,
    /** Do not relight. The light stays as it was until something else near it changes. */
    NONE
}
