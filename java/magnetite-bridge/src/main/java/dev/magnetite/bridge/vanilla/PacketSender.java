package dev.magnetite.bridge.vanilla;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.logging.NativeLogHandler;
import dev.magnetite.bridge.net.PlayerChannel;
import dev.magnetite.bridge.net.PlayerChannels;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.network.protocol.BundlePacket;
import net.minecraft.network.protocol.Packet;
import net.minecraft.server.level.ServerPlayer;

/** Sends packets plugins build to a player, written by the Minecraft codec and sent by Rust. */
public final class PacketSender {

    /** The host call that sends ready frames to one player. */
    public static final int PACKET_SEND = 160;

    private static final Logger LOGGER = Logger.getLogger(NativeLogHandler.SERVER_LOGGER);
    private static final Set<Class<?>> WARNED = ConcurrentHashMap.newKeySet();

    private PacketSender() {
    }

    /** Sends a play packet to a player, with nothing sent to a player who left. */
    public static void send(ServerPlayer player, Packet<?> packet) {
        List<byte[]> frames = new ArrayList<>();
        try {
            frames(packet, frames);
        } catch (RuntimeException e) {
            if (WARNED.add(packet.getClass())) {
                LOGGER.log(Level.WARNING, "Could not encode " + packet.getClass().getName() + ", it is dropped", e);
            }
            return;
        }
        // A plugin that wraps the channel gets this very object back, not a copy read from the frames.
        PlayerChannel channel = PlayerChannels.of(player.getUUID());
        VanillaLayer.Session session = channel != null && channel.isWrapped()
                && channel.session() instanceof VanillaLayer.Session s ? s : null;
        if (session != null) {
            session.expect(packet, frames);
        }
        Wire.Writer w = new Wire.Writer().i32(player.getId()).i32(frames.size());
        for (byte[] frame : frames) {
            w.bytes(frame);
        }
        HostCall.Result result = HostCall.call(PACKET_SEND, 0, w.toBytes());
        if (!result.ok() && session != null) {
            session.forget(packet);
        }
        if (!result.ok() && WARNED.add(packet.getClass())) {
            LOGGER.warning("Rust refused " + packet.getClass().getName() + " with code " + result.code() + ", it is dropped");
        }
    }

    /** Writes the frames of a play packet for the client, a varint id then the body each. */
    public static void frames(Packet<?> packet, List<byte[]> out) {
        Protocols.Table table = VanillaRuntime.protocols().table(Protocols.PLAY, Protocols.CLIENTBOUND);
        if (packet instanceof BundlePacket<?> bundle) {
            byte[] delimiter = VanillaRuntime.protocols().delimiterFrame;
            out.add(delimiter);
            for (Packet<?> sub : bundle.subPackets()) {
                frames(sub, out);
            }
            out.add(delimiter);
        } else if (packet instanceof RawPacket raw) {
            out.add(raw.frame());
        } else {
            out.add(encode(table, packet));
        }
    }

    private static byte[] encode(Protocols.Table table, Packet<?> packet) {
        if (table.codec == null) {
            throw new IllegalStateException("No play codec");
        }
        ByteBuf buf = Unpooled.buffer();
        table.codec.encode(buf, packet);
        return ByteBufUtil.getBytes(buf);
    }
}
