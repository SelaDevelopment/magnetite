package dev.magnetite.bridge.vanilla;

import io.netty.util.concurrent.FastThreadLocal;
import java.util.Arrays;
import java.util.concurrent.TimeUnit;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.game.ClientboundAnimatePacket;
import net.minecraft.network.protocol.game.ClientboundEntityPositionSyncPacket;
import net.minecraft.network.protocol.game.ClientboundMoveEntityPacket;
import net.minecraft.network.protocol.game.ClientboundRotateHeadPacket;
import net.minecraft.network.protocol.game.ClientboundSetEntityDataPacket;
import net.minecraft.network.protocol.game.ClientboundSetEntityMotionPacket;
import net.minecraft.network.protocol.game.ClientboundSetEquipmentPacket;
import net.minecraft.network.protocol.game.ClientboundSoundEntityPacket;
import net.minecraft.network.protocol.game.ClientboundSoundPacket;
import net.minecraft.network.protocol.game.ClientboundTrackedWaypointPacket;
import net.minecraft.network.protocol.game.ClientboundUpdateAttributesPacket;
import org.jspecify.annotations.Nullable;

/** Packets that go to everyone near. Players of one network thread get the same object. */
final class SharedPackets {

    private static final int SLOTS = 1 << 13;
    private static final int LONGEST = 160;
    // Equal bytes after this time are another packet.
    private static final long WINDOW_NANOS = TimeUnit.MILLISECONDS.toNanos(40);
    private static final FastThreadLocal<SharedPackets> LOCAL = new FastThreadLocal<>() {
        @Override
        protected SharedPackets initialValue() {
            return new SharedPackets();
        }
    };

    private final @Nullable Known[] slots = new Known[SLOTS];

    private SharedPackets() {
    }

    /** One packet with its frame. */
    record Known(byte[] frame, int hash, Packet<?> packet, long at) {
    }

    /** Returns the packets of this thread. */
    static SharedPackets local() {
        return LOCAL.get();
    }

    /** Tells whether the server sends packets of a class to everyone near. */
    static boolean wide(Class<?> type) {
        return ClientboundMoveEntityPacket.class.isAssignableFrom(type)
                || type == ClientboundRotateHeadPacket.class
                || type == ClientboundSetEntityMotionPacket.class
                || type == ClientboundEntityPositionSyncPacket.class
                || type == ClientboundAnimatePacket.class
                || type == ClientboundSoundPacket.class
                || type == ClientboundSoundEntityPacket.class
                || type == ClientboundTrackedWaypointPacket.class;
    }

    /** Tells whether a class changes an entity for everyone near and holds its id first. */
    static boolean changes(Class<?> type) {
        return type == ClientboundSetEntityDataPacket.class || type == ClientboundUpdateAttributesPacket.class
                || type == ClientboundSetEquipmentPacket.class;
    }

    /** Tells whether a frame is short enough to look up. */
    static boolean fits(int length) {
        return length <= LONGEST;
    }

    static int hash(byte[] data, int from, int to) {
        int hash = 1;
        for (int i = from; i < to; i++) {
            hash = 31 * hash + data[i];
        }
        return hash ^ hash >>> 15;
    }

    /** Returns the packet another player got for the same frame a moment ago. */
    @Nullable Known find(byte[] data, int from, int to, int hash, long now) {
        Known known = slots[hash & SLOTS - 1];
        return known != null && known.hash == hash && now - known.at < WINDOW_NANOS
                && Arrays.equals(known.frame, 0, known.frame.length, data, from, to) ? known : null;
    }

    /** Keeps a packet for the next players. */
    void keep(Known known) {
        slots[known.hash & SLOTS - 1] = known;
    }
}
