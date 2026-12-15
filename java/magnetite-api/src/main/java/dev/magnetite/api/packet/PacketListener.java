package dev.magnetite.api.packet;

/** Receives packets on network threads. */
@FunctionalInterface
public interface PacketListener {

    /** Handles one packet. The event and its buffers are only valid during this call. */
    void onPacket(PacketEvent event);
}
