package dev.magnetite.bridge.vanilla;

import com.google.common.collect.MapMaker;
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
import java.util.concurrent.ConcurrentMap;
import java.util.concurrent.atomic.AtomicLong;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.network.protocol.BundlePacket;
import net.minecraft.network.protocol.Packet;
import net.minecraft.server.level.ServerPlayer;
import org.jspecify.annotations.Nullable;

/** Sends packets plugins build to a player, written by the Minecraft codec and sent by Rust. */
public final class PacketSender {

    /** The host call that sends ready frames to one player. */
    public static final int PACKET_SEND = 160;

    // Drops the frames Rust keeps for further players.
    private static final int PACKETS_FORGET = 166;
    // The frame count that stands for the frames Rust keeps, and the answer when it has none.
    private static final int KEPT = -1;
    private static final int NOT_KEPT = -4;

    private static final Logger LOGGER = Logger.getLogger(NativeLogHandler.SERVER_LOGGER);
    private static final Set<Class<?>> WARNED = ConcurrentHashMap.newKeySet();

    // Packets sent in this tick that may go to more players. Others can change between two players.
    private static final ConcurrentMap<Packet<?>, Written> WRITTEN = new MapMaker().weakKeys().makeMap();
    private static final AtomicLong KEYS = new AtomicLong();
    private static volatile boolean kept;

    // The frames of a packet and the key they get in Rust with the second player.
    private static final class Written {
        private final List<byte[]> frames;
        private final long key = KEYS.incrementAndGet();
        private volatile boolean inRust;

        Written(List<byte[]> frames) {
            this.frames = frames;
        }
    }

    private PacketSender() {
    }

    /** Forgets the packets of the last tick. */
    public static void tick() {
        if (!WRITTEN.isEmpty()) {
            WRITTEN.clear();
        }
        if (kept) {
            kept = false;
            HostCall.call(PACKETS_FORGET, 0, new byte[0]);
        }
    }

    /** Sends a play packet to a player, with nothing sent to a player who left. */
    public static void send(ServerPlayer player, Packet<?> packet) {
        Written known = packet instanceof Record ? WRITTEN.get(packet) : null;
        Written written = known != null ? known : write(packet);
        if (written == null) {
            return;
        }
        // A plugin that wraps the channel gets this very object back, not a copy read from the frames.
        PlayerChannel channel = PlayerChannels.of(player.getUUID());
        VanillaLayer.Session session = channel != null && channel.isWrapped()
                && channel.session() instanceof VanillaLayer.Session s ? s : null;
        if (session != null) {
            session.expect(packet, written.frames);
        }
        HostCall.Result result = deliver(player.getId(), written, known != null);
        if (!result.ok() && session != null) {
            session.forget(packet);
        }
        if (!result.ok() && WARNED.add(packet.getClass())) {
            LOGGER.warning("Rust refused " + packet.getClass().getName() + " with code " + result.code() + ", it is dropped");
        }
    }

    private static @Nullable Written write(Packet<?> packet) {
        List<byte[]> frames = new ArrayList<>();
        try {
            frames(packet, frames);
        } catch (RuntimeException e) {
            if (WARNED.add(packet.getClass())) {
                LOGGER.log(Level.WARNING, "Could not encode " + packet.getClass().getName() + ", it is dropped", e);
            }
            return null;
        }
        Written written = new Written(frames);
        if (packet instanceof Record) {
            WRITTEN.put(packet, written);
        }
        return written;
    }

    // Rust keeps the frames from the second player on, so the next ones only need the key.
    private static HostCall.Result deliver(int player, Written written, boolean again) {
        if (again && written.inRust) {
            Wire.Writer w = new Wire.Writer().i32(player).i64(written.key).i32(KEPT);
            HostCall.Result result = HostCall.call(PACKET_SEND, 0, w.toBytes());
            if (result.code() != NOT_KEPT) {
                return result;
            }
        }
        Wire.Writer w = new Wire.Writer().i32(player).i64(again ? written.key : 0).i32(written.frames.size());
        for (byte[] frame : written.frames) {
            w.bytes(frame);
        }
        HostCall.Result result = HostCall.call(PACKET_SEND, 0, w.toBytes());
        if (again && result.ok()) {
            written.inRust = true;
            kept = true;
        }
        return result;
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
