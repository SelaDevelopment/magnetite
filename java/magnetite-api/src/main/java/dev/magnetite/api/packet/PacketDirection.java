package dev.magnetite.api.packet;

/** Which way a packet travels. */
public enum PacketDirection {
    /** Client to server. */
    SERVERBOUND,
    /** Server to client. */
    CLIENTBOUND
}
