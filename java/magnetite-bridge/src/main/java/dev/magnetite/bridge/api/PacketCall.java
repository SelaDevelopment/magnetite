package dev.magnetite.bridge.api;

import dev.magnetite.api.packet.PacketEvent;
import dev.magnetite.api.packet.PacketType;
import java.net.InetSocketAddress;
import java.nio.ByteBuffer;
import org.bukkit.entity.Player;
import org.jspecify.annotations.Nullable;

/** One packet on its way through the listeners. */
final class PacketCall implements PacketEvent {

    private final @Nullable Player player;
    private final InetSocketAddress address;
    private final long connection;
    private PacketType type;
    private byte[] body;
    private boolean cancelled;
    private boolean replaced;

    PacketCall(PacketType type, byte[] body, @Nullable Player player, InetSocketAddress address, long connection) {
        this.type = type;
        this.body = body;
        this.player = player;
        this.address = address;
        this.connection = connection;
    }

    byte[] body() {
        return body;
    }

    @Override
    public PacketType type() {
        return type;
    }

    @Override
    public @Nullable Player player() {
        return player;
    }

    @Override
    public InetSocketAddress address() {
        return address;
    }

    @Override
    public long connectionId() {
        return connection;
    }

    @Override
    public ByteBuffer payload() {
        return ByteBuffer.wrap(body).asReadOnlyBuffer();
    }

    @Override
    public boolean isCancelled() {
        return cancelled;
    }

    @Override
    public void setCancelled(boolean cancelled) {
        this.cancelled = cancelled;
    }

    @Override
    public void replace(ByteBuffer payload) {
        replace(type, payload);
    }

    @Override
    public void replace(PacketType type, ByteBuffer payload) {
        if (type.state() != this.type.state() || type.direction() != this.type.direction()) {
            throw new IllegalArgumentException("A packet of " + this.type.state() + " " + this.type.direction()
                    + " cannot become " + type);
        }
        this.type = type;
        body = Packets.copy(payload);
        replaced = true;
    }

    @Override
    public boolean isReplaced() {
        return replaced;
    }
}
