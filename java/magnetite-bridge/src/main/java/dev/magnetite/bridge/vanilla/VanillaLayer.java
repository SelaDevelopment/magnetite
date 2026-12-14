package dev.magnetite.bridge.vanilla;

import com.google.common.collect.MapMaker;
import dev.magnetite.bridge.net.ConnectionHandler;
import dev.magnetite.bridge.net.PacketCodec;
import dev.magnetite.bridge.net.PacketInterest;
import dev.magnetite.bridge.net.PacketLayer;
import dev.magnetite.bridge.net.PlayerChannel;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.ByteBufUtil;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelPipeline;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Queue;
import java.util.Set;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.TimeUnit;
import net.minecraft.network.Connection;
import net.minecraft.network.PacketListener;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.protocol.BundlePacket;
import net.minecraft.network.protocol.Packet;
import net.minecraft.network.protocol.PacketFlow;
import net.minecraft.network.protocol.game.ClientboundBundlePacket;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** Minecraft packet objects for hooked connections, decoded only for packets plugins name. */
final class VanillaLayer implements PacketLayer {

    private static final String BUNDLE = "net/minecraft/network/protocol/game/ClientboundBundlePacket";

    // Which ids of each state and direction plugins want as objects, for one wanted set version.
    private record Wanted(Protocols protocols, int version, boolean[][][] ids, boolean bundles) {
    }

    // A packet a plugin sent, with the frames it comes back as.
    private record Sent(Packet<?> packet, List<byte[]> frames, long at) {
    }

    // How many sent packets one frame is compared with, and how long one may take to come back.
    private static final int SENT_DEPTH = 64;
    private static final long SENT_NANOS = TimeUnit.SECONDS.toNanos(10);

    private volatile @Nullable Wanted wanted;

    @Override
    public ConnectionHandler packetHandler(Channel channel) {
        Connection connection = new Connection(channel);
        if (channel instanceof PlayerChannel player && player.session() instanceof Session session) {
            session.connection = connection;
        }
        return connection;
    }

    @Override
    public PacketLayer.Session session(boolean play) {
        return new Session(play ? Protocols.PLAY : Protocols.HANDSHAKE);
    }

    @Override
    public void bind(CraftPlayer player, ConnectionHandler handler) {
        VanillaRuntime.refresh();
        if (handler instanceof Connection connection) {
            Players.connect(player.getHandle(), connection);
        }
    }

    private Wanted wanted() {
        Protocols protocols = VanillaRuntime.protocols();
        int version = PacketInterest.version();
        Wanted w = wanted;
        if (w != null && w.version == version && w.protocols == protocols) {
            return w;
        }
        boolean all = PacketInterest.all();
        Set<String> names = Set.copyOf(PacketInterest.names());
        boolean[][][] ids = new boolean[5][2][];
        for (int state = 0; state < 5; state++) {
            for (int dir = 0; dir < 2; dir++) {
                Class<?>[] classes = protocols.table(state, dir).classes;
                boolean[] want = new boolean[classes.length];
                for (int id = 0; id < classes.length; id++) {
                    want[id] = classes[id] != null && (all || named(classes[id], names));
                }
                ids[state][dir] = want;
            }
        }
        w = new Wanted(protocols, version, ids, all || names.contains(BUNDLE));
        wanted = w;
        return w;
    }

    // True when a plugin names the class, a parent of it or a type nested in it.
    private static boolean named(Class<?> packet, Set<String> names) {
        String own = internal(packet);
        for (String n : names) {
            if (n.startsWith(own + "$")) {
                return true;
            }
        }
        for (Class<?> c = packet; c != null && c != Object.class && c != Record.class; c = c.getSuperclass()) {
            if (names.contains(internal(c))) {
                return true;
            }
            for (Class<?> i : c.getInterfaces()) {
                if (names.contains(internal(i))) {
                    return true;
                }
            }
        }
        return false;
    }

    private static String internal(Class<?> c) {
        return c.getName().replace('.', '/');
    }

    // The varint packet id at the start of a frame, minus one when there is none.
    static int id(ByteBuf frame) {
        int value = 0;
        int at = frame.readerIndex();
        for (int shift = 0; shift < 35; shift += 7) {
            if (at >= frame.writerIndex()) {
                return -1;
            }
            byte b = frame.getByte(at++);
            value |= (b & 0x7f) << shift;
            if (b >= 0) {
                return value;
            }
        }
        return -1;
    }

    // The intent of a handshake frame, read past the protocol version, host and port.
    private static int intent(ByteBuf frame) {
        ByteBuf in = frame.duplicate();
        try {
            readVarInt(in);
            readVarInt(in);
            int host = readVarInt(in);
            in.skipBytes(host + 2);
            return readVarInt(in);
        } catch (RuntimeException e) {
            return 2;
        }
    }

    private static int readVarInt(ByteBuf in) {
        int value = 0;
        for (int shift = 0; shift < 35; shift += 7) {
            byte b = in.readByte();
            value |= (b & 0x7f) << shift;
            if (b >= 0) {
                return value;
            }
        }
        throw new IllegalArgumentException("varint too long");
    }

    private static ByteBuf encode(Protocols.Table table, Packet<?> packet) {
        if (table.codec == null) {
            throw new IllegalStateException("No codec for " + packet.type());
        }
        ByteBuf out = Unpooled.buffer();
        table.codec.encode(out, packet);
        return out;
    }

    /** The codec state of one channel. Each direction is tracked where frames enter and leave. */
    final class Session implements PacketLayer.Session {
        private final Map<Object, byte[]> originals = new MapMaker().weakKeys().makeMap();
        private final Queue<Sent> sent = new ConcurrentLinkedQueue<>();
        private volatile @Nullable Connection connection;
        private int inDecode;
        private int inEncode;
        private int outDecode;
        private int outEncode;

        Session(int state) {
            inDecode = state;
            inEncode = state;
            outDecode = state;
            outEncode = state;
        }

        // The state after a frame of one direction.
        private int advance(int state, int dir, int id, ByteBuf frame) {
            Protocols.Table table = VanillaRuntime.protocols().table(state, dir);
            if (!table.terminal(id)) {
                return state;
            }
            return Protocols.next(state, state == Protocols.HANDSHAKE ? intent(frame) : 0);
        }

        @Override
        public Object fromClient(ByteBuf frame) {
            int id = id(frame);
            int state = inDecode;
            inDecode = advance(state, Protocols.SERVERBOUND, id, frame);
            if (state == Protocols.PLAY && id == VanillaRuntime.protocols().serverClose) {
                menu(0);
            }
            return toObject(frame, state, Protocols.SERVERBOUND, id, PacketFlow.SERVERBOUND);
        }

        @Override
        public List<Object> forClient(List<ByteBuf> frames, boolean objects) {
            List<Object> out = new ArrayList<>(frames.size());
            Wanted w = objects ? wanted() : null;
            for (int i = 0; i < frames.size(); i++) {
                ByteBuf frame = frames.get(i);
                Sent own = w == null ? null : claim(frames, i);
                if (own != null) {
                    for (ByteBuf part : frames.subList(i, i + own.frames.size())) {
                        track(id(part), part);
                        part.release();
                    }
                    if (own.packet instanceof Record && own.frames.size() == 1) {
                        originals.put(own.packet, own.frames.get(0));
                    }
                    out.add(own.packet);
                    i += own.frames.size() - 1;
                    continue;
                }
                int id = id(frame);
                int state = outDecode;
                outDecode = advance(state, Protocols.CLIENTBOUND, id, frame);
                if (state == Protocols.PLAY) {
                    track(id, frame);
                }
                if (w == null) {
                    out.add(frame);
                    continue;
                }
                Protocols.Table table = w.protocols.table(state, Protocols.CLIENTBOUND);
                int end = w.bundles && state == Protocols.PLAY && id == table.delimiter ? closing(frames, i, table) : -1;
                if (end < 0) {
                    out.add(toObject(frame, state, Protocols.CLIENTBOUND, id, PacketFlow.CLIENTBOUND));
                    continue;
                }
                List<Packet<? super ClientGamePacketListener>> subs = new ArrayList<>();
                frame.release();
                for (int j = i + 1; j < end; j++) {
                    ByteBuf sub = frames.get(j);
                    @SuppressWarnings("unchecked")
                    Packet<? super ClientGamePacketListener> packet = (Packet<? super ClientGamePacketListener>)
                            toObject(sub, state, Protocols.CLIENTBOUND, id(sub), PacketFlow.CLIENTBOUND);
                    subs.add(packet);
                }
                frames.get(end).release();
                out.add(new ClientboundBundlePacket(subs));
                i = end;
            }
            return out;
        }

        /** Notes a packet a plugin sends before its frames pass Rust. */
        void expect(Packet<?> packet, List<byte[]> frames) {
            sent.add(new Sent(packet, frames, System.nanoTime()));
        }

        /** Drops a noted packet Rust refused. */
        void forget(Packet<?> packet) {
            sent.removeIf(s -> s.packet == packet);
        }

        // The noted packet whose frames start here, if any.
        private @Nullable Sent claim(List<ByteBuf> frames, int from) {
            if (sent.isEmpty() || outDecode != Protocols.PLAY) {
                return null;
            }
            long now = System.nanoTime();
            int seen = 0;
            for (Iterator<Sent> it = sent.iterator(); it.hasNext() && seen < SENT_DEPTH; seen++) {
                Sent s = it.next();
                if (matches(s.frames, frames, from)) {
                    it.remove();
                    return s;
                }
                if (now - s.at > SENT_NANOS) {
                    it.remove();
                }
            }
            return null;
        }

        private static boolean matches(List<byte[]> want, List<ByteBuf> frames, int from) {
            if (want.isEmpty() || want.size() > frames.size() - from) {
                return false;
            }
            for (int i = 0; i < want.size(); i++) {
                ByteBuf frame = frames.get(from + i);
                byte[] bytes = want.get(i);
                if (frame.readableBytes() != bytes.length || !ByteBufUtil.equals(frame, Unpooled.wrappedBuffer(bytes))) {
                    return false;
                }
            }
            return true;
        }

        int clientState() {
            return inDecode;
        }

        int serverState() {
            return outEncode;
        }

        @Override
        public boolean inPlay() {
            return outDecode == Protocols.PLAY;
        }

        @Override
        public ChannelHandler decoder() {
            ProtocolInfo<?> info = VanillaRuntime.protocols().table(inDecode, Protocols.SERVERBOUND).info;
            return info == null ? new PacketCodec.Decoder() : decoder(info);
        }

        private <T extends PacketListener> ChannelHandler decoder(ProtocolInfo<T> info) {
            return new FrameDecoder<>(info, this, inDecode);
        }

        @Override
        public ChannelHandler encoder() {
            ProtocolInfo<?> info = VanillaRuntime.protocols().table(outEncode, Protocols.CLIENTBOUND).info;
            return info == null ? new PacketCodec.Encoder() : encoder(info);
        }

        private <T extends PacketListener> ChannelHandler encoder(ProtocolInfo<T> info) {
            return new FrameEncoder<>(info, this, outEncode);
        }

        @Override
        public void align(ChannelPipeline pipeline) {
            if (pipeline.get("decoder") instanceof FrameDecoder<?> d && d.state != inDecode) {
                pipeline.replace(d, "decoder", decoder());
            }
            ChannelHandler old = pipeline.get("encoder");
            if (old instanceof PacketCodec.Encoder || old instanceof FrameEncoder<?> e && e.state != outEncode) {
                pipeline.replace(old, "encoder", encoder());
            }
        }

        // Follows the menu the client shows, from the packets that open and close one.
        private void track(int id, ByteBuf frame) {
            Protocols protocols = VanillaRuntime.protocols();
            if (id == protocols.clientClose) {
                menu(0);
            } else if (id == protocols.openScreen) {
                ByteBuf in = frame.duplicate();
                try {
                    readVarInt(in);
                    menu(readVarInt(in));
                } catch (RuntimeException e) {
                    // A cut frame changes nothing.
                }
            }
        }

        private void menu(int containerId) {
            Connection c = connection;
            if (c != null && c.getPacketListener() instanceof ServerGamePacketListenerImpl game) {
                Players.showMenu(game.player, containerId);
            }
        }

        // The index of the delimiter that closes a bundle within the batch, minus one without one.
        private static int closing(List<ByteBuf> frames, int open, Protocols.Table table) {
            for (int j = open + 1; j < frames.size(); j++) {
                if (id(frames.get(j)) == table.delimiter) {
                    return j;
                }
            }
            return -1;
        }

        // A packet object for a wanted id that decodes whole, else a raw packet. Releases the frame.
        private Object toObject(ByteBuf frame, int state, int dir, int id, PacketFlow flow) {
            byte[] bytes;
            try {
                // Frames from Rust are exact heap arrays, so this takes the array without a copy.
                bytes = ByteBufUtil.getBytes(frame, frame.readerIndex(), frame.readableBytes(), false);
            } finally {
                frame.release();
            }
            Wanted w = wanted();
            Protocols.Table table = w.protocols.table(state, dir);
            boolean[] want = w.ids[state][dir];
            if (id >= 0 && id < want.length && want[id] && table.codec != null) {
                try {
                    ByteBuf in = Unpooled.wrappedBuffer(bytes);
                    Packet<?> packet = table.codec.decode(in);
                    if (!in.isReadable()) {
                        // Reflection cannot change a record, so an untouched one goes out as is.
                        if (packet instanceof Record) {
                            originals.put(packet, bytes);
                        }
                        return packet;
                    }
                } catch (RuntimeException e) {
                    // A body that does not decode stays raw.
                }
            }
            return new RawPacket(table.type(id, flow), id, bytes, table.terminal(id));
        }

        @Override
        public boolean clientFrames(Object msg, List<ByteBuf> out) {
            switch (msg) {
                case ByteBuf frame -> {
                    outEncode = advance(outEncode, Protocols.CLIENTBOUND, id(frame), frame);
                    out.add(frame);
                }
                case RawPacket raw -> {
                    ByteBuf frame = Unpooled.wrappedBuffer(raw.frame());
                    outEncode = advance(outEncode, Protocols.CLIENTBOUND, raw.id(), frame);
                    out.add(frame);
                }
                case BundlePacket<?> bundle -> {
                    byte[] delimiter = VanillaRuntime.protocols().delimiterFrame;
                    out.add(Unpooled.wrappedBuffer(delimiter));
                    for (Packet<?> sub : bundle.subPackets()) {
                        if (!clientFrames(sub, out)) {
                            return false;
                        }
                    }
                    out.add(Unpooled.wrappedBuffer(delimiter));
                }
                case Packet<?> packet -> {
                    byte[] bytes = originals.remove(packet);
                    ByteBuf frame = bytes != null ? Unpooled.wrappedBuffer(bytes)
                            : encode(VanillaRuntime.protocols().table(outEncode, Protocols.CLIENTBOUND), packet);
                    outEncode = advance(outEncode, Protocols.CLIENTBOUND, id(frame), frame);
                    out.add(frame);
                }
                default -> {
                    return false;
                }
            }
            return true;
        }

        @Override
        public @Nullable ByteBuf serverFrame(Object msg) {
            ByteBuf frame;
            if (msg instanceof ByteBuf b) {
                frame = b.retain();
            } else if (msg instanceof RawPacket raw) {
                frame = Unpooled.wrappedBuffer(raw.frame());
            } else if (msg instanceof Packet<?> packet) {
                byte[] bytes = originals.remove(packet);
                frame = bytes != null ? Unpooled.wrappedBuffer(bytes)
                        : encode(VanillaRuntime.protocols().table(inEncode, Protocols.SERVERBOUND), packet);
            } else {
                return null;
            }
            inEncode = advance(inEncode, Protocols.SERVERBOUND, id(frame), frame);
            return frame;
        }

        @Override
        public void enterPlay() {
            inDecode = Protocols.PLAY;
            inEncode = Protocols.PLAY;
            outDecode = Protocols.PLAY;
            outEncode = Protocols.PLAY;
        }
    }
}
