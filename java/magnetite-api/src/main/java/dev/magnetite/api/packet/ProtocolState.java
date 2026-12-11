package dev.magnetite.api.packet;

/** Connection protocol states. Packet ids are only unique within one state and direction. */
public enum ProtocolState {
    /** First packet of every connection. */
    HANDSHAKE,
    /** Server list ping. */
    STATUS,
    /** Authentication, encryption and compression setup. */
    LOGIN,
    /** Registries, tags, known packs and resource packs before play. */
    CONFIGURATION,
    /** In game. */
    PLAY
}
