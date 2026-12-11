package dev.magnetite.bridge.vanilla;

import java.util.Arrays;
import net.minecraft.network.PacketListener;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketType;
import org.jspecify.annotations.Nullable;

/** A packet no plugin names, carrying its real type and exact frame, sent back unchanged. */
public final class RawPacket implements Packet<PacketListener> {

    private final PacketType<? extends Packet<PacketListener>> type;
    private final int id;
    private final byte[] frame;
    private final boolean terminal;

    @SuppressWarnings("unchecked")
    RawPacket(PacketType<?> type, int id, byte[] frame, boolean terminal) {
        this.type = (PacketType<? extends Packet<PacketListener>>) type;
        this.id = id;
        this.frame = frame;
        this.terminal = terminal;
    }

    @Override
    public PacketType<? extends Packet<PacketListener>> type() {
        return type;
    }

    @Override
    public void handle(PacketListener listener) {
        // Rust handles every packet.
    }

    @Override
    public boolean isTerminal() {
        return terminal;
    }

    /** Returns the packet id the host assigned to the frame. */
    public int id() {
        return id;
    }

    /** Returns the frame, the packet id then the body, not copied. */
    public byte[] frame() {
        return frame;
    }

    @Override
    public boolean equals(@Nullable Object o) {
        return this == o || o instanceof RawPacket r && id == r.id && Arrays.equals(frame, r.frame);
    }

    @Override
    public int hashCode() {
        return 31 * id + Arrays.hashCode(frame);
    }

    @Override
    public String toString() {
        return "RawPacket[" + type + ", " + frame.length + " bytes]";
    }
}
