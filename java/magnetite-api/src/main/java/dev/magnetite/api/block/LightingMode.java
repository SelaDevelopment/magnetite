package dev.magnetite.api.block;

/** When a block batch relights the blocks it changed. */
public enum LightingMode {
    /** Relight in P5 before the tick publishes. Slowest; clients never see stale light. */
    IMMEDIATE,
    /** Relight on the lighting pool; clients get light updates when it finishes. Default. */
    DEFERRED,
    /** Do not relight. The caller fixes lighting itself. */
    NONE
}
