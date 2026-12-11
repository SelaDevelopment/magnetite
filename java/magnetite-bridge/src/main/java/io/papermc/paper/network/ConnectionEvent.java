package io.papermc.paper.network;

/** User events fired through a connection pipeline when its codec changes, like on Paper. */
public enum ConnectionEvent {
    /** Compression was turned on or its threshold changed. */
    COMPRESSION_THRESHOLD_SET,
    /** Compression was turned off. */
    COMPRESSION_DISABLED
}
