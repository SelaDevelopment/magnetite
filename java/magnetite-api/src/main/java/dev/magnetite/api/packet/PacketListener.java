package dev.magnetite.api.packet;

/** Receives packets on network threads, so it must be thread safe, fast and non blocking. */
@FunctionalInterface
public interface PacketListener {

    /** Handles one packet. The event and its buffers are only valid during this call. */
    void onPacket(PacketEvent event);
}
