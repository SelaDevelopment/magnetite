package dev.magnetite.bridge.vanilla;

import com.destroystokyo.paper.profile.CraftPlayerProfile;
import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.net.Batch;
import dev.magnetite.bridge.net.ConnectionHandler;
import dev.magnetite.bridge.net.Frames;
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
import io.netty.handler.codec.DecoderException;
import io.netty.util.concurrent.FastThreadLocal;
import java.lang.reflect.RecordComponent;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashSet;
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
import net.minecraft.network.protocol.game.ClientboundAddEntityPacket;
import net.minecraft.network.protocol.game.ClientboundBundlePacket;
import net.minecraft.network.protocol.game.ClientGamePacketListener;
import net.minecraft.network.protocol.game.ClientboundEntityEventPacket;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import net.minecraft.server.network.ServerGamePacketListenerImpl;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** Minecraft packet objects for hooked connections. */
final class VanillaLayer implements PacketLayer {

    private static final String BUNDLE = "net/minecraft/network/protocol/game/ClientboundBundlePacket";

    // The intent of a client another server sends.
    private static final int TRANSFER = 3;

    // Which ids of each state and direction plugins want as objects.
    private record Wanted(Protocols protocols, int version, boolean[][][] ids, boolean bundles, byte[] reach) {
        byte reach(int id) {
            return id >= 0 && id < reach.length ? reach[id] : 0;
        }
    }

    // Packets that go to everyone near.
    private static final byte WIDE = 1;
    // The same for packets that change an entity.
    private static final byte CHANGE = 2;
    private static final byte SPAWN = 3;
    // An entity event. Its entity id is a whole int.
    private static final byte EVENT = 4;

    // Records whose parts cannot change either.
    private static final ClassValue<Boolean> FIXED = new ClassValue<>() {
        @Override
        protected Boolean computeValue(Class<?> type) {
            return type.isRecord() && Arrays.stream(type.getRecordComponents()).map(RecordComponent::getType)
                    .noneMatch(t -> t.isArray() || Iterable.class.isAssignableFrom(t) || Map.class.isAssignableFrom(t));
        }
    };

    // A packet a plugin sent.
    private record Sent(Packet<?> packet, List<byte[]> frames, long at) {
    }

    // How many sent packets one frame is compared with.
    private static final int SENT_DEPTH = 64;
    private static final long SENT_NANOS = TimeUnit.SECONDS.toNanos(10);

    // Longer packets do not keep their buffer.
    private static final int MOST_SCRATCH = 1 << 18;
    private static final FastThreadLocal<ByteBuf> SCRATCH = new FastThreadLocal<>() {
        @Override
        protected ByteBuf initialValue() {
            return Unpooled.buffer(1024);
        }
    };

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
    public byte[] account(String name, String digest, @Nullable InetAddress address) {
        return SessionCheck.ask(name, digest, address);
    }

    @Override
    public ServerCommonPacketListenerImpl pending(ConnectionHandler handler, PlayerProfile profile) {
        Connection connection = (Connection) handler;
        PendingListener listener = new PendingListener(connection, CraftPlayerProfile.asAuthlib(profile));
        connection.setListener(listener);
        return listener;
    }

    @Override
    public @Nullable ServerCommonPacketListenerImpl playing(CraftPlayer player) {
        return player.getHandle().connection;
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
        Class<?>[] play = protocols.table(Protocols.PLAY, Protocols.CLIENTBOUND).classes;
        byte[] reach = new byte[play.length];
        for (int id = 0; id < play.length; id++) {
            if (play[id] != null) {
                reach[id] = play[id] == ClientboundAddEntityPacket.class ? SPAWN
                        : play[id] == ClientboundEntityEventPacket.class ? EVENT
                        : SharedPackets.changes(play[id]) ? CHANGE : SharedPackets.wide(play[id]) ? WIDE : 0;
            }
        }
        w = new Wanted(protocols, version, ids, all || names.contains(BUNDLE), reach);
        wanted = w;
        return w;
    }

    // True when a plugin names the class.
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

    // The varint packet id at the start of a frame.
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

    // The intent of a handshake frame.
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
        ByteBuf scratch = SCRATCH.get().clear();
        table.codec.encode(scratch, packet);
        int length = scratch.readableBytes();
        ByteBuf out = Frames.buffer(scratch.array(), 0, length);
        if (length > MOST_SCRATCH) {
            SCRATCH.remove();
        }
        return out;
    }

    /** The codec state of one channel. Each direction is tracked where frames enter and leave. */
    final class Session implements PacketLayer.Session {
        private final KnownFrames fromClient = new KnownFrames();
        private final KnownFrames forClient = new KnownFrames();
        private final Queue<Sent> sent = new ConcurrentLinkedQueue<>();
        private volatile @Nullable Connection connection;
        private volatile @Nullable LoginLink login;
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

        private int advance(int state, int dir, int id, Frames frames, int index) {
            return VanillaRuntime.protocols().table(state, dir).terminal(id)
                    ? advance(state, dir, id, frames.view(index)) : state;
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
            LoginLink link = state == Protocols.LOGIN ? login : null;
            byte[] bytes;
            try {
                if (link != null) {
                    link.arrives(type(state, Protocols.SERVERBOUND, id));
                }
                // Frames from Rust are exact heap arrays.
                bytes = ByteBufUtil.getBytes(frame, frame.readerIndex(), frame.readableBytes(), false);
            } finally {
                frame.release();
            }
            return toObject(bytes, wanted(), state, Protocols.SERVERBOUND, id);
        }

        @Override
        public Batch forClient(Frames frames, boolean objects) {
            Batch out = new Batch(frames.count());
            // Plugins see the first state of an entity in line with its spawn.
            Set<Integer> spawned = null;
            Wanted w = objects ? wanted() : null;
            SharedPackets shared = SharedPackets.local();
            long now = System.nanoTime();
            for (int i = 0; i < frames.count(); i++) {
                Sent own = w == null ? null : claim(frames, i);
                if (own != null) {
                    int end = i + own.frames.size();
                    for (int part = i; part < end; part++) {
                        track(frames.id(part), frames, part);
                    }
                    if (own.frames.size() == 1 && FIXED.get(own.packet.getClass())) {
                        forClient.add(own.packet, own.frames.get(0));
                    }
                    out.add(own.packet, false);
                    i = end - 1;
                    continue;
                }
                int id = frames.id(i);
                int state = outDecode;
                byte reach = w != null && state == Protocols.PLAY ? w.reach(id) : 0;
                if (reach == SPAWN) {
                    if (spawned == null) {
                        spawned = new HashSet<>();
                    }
                    spawned.add(frames.second(i));
                } else if (reach != 0 && SharedPackets.fits(frames.end(i) - frames.start(i))
                        && (reach == WIDE || spawned == null
                                || !spawned.contains(reach == EVENT ? frames.secondInt(i) : frames.second(i)))) {
                    out.add(wide(frames, i, w, id, shared, now), true);
                    continue;
                }
                outDecode = advance(state, Protocols.CLIENTBOUND, id, frames, i);
                if (state == Protocols.PLAY) {
                    track(id, frames, i);
                }
                if (w == null) {
                    out.add(frames.buffer(i), false);
                    continue;
                }
                Protocols.Table table = w.protocols.table(state, Protocols.CLIENTBOUND);
                int end = w.bundles && state == Protocols.PLAY && id == table.delimiter ? closing(frames, i, table) : -1;
                if (end < 0) {
                    out.add(toObject(frames.bytes(i), w, state, Protocols.CLIENTBOUND, id), false);
                    continue;
                }
                List<Packet<? super ClientGamePacketListener>> subs = new ArrayList<>();
                for (int j = i + 1; j < end; j++) {
                    @SuppressWarnings("unchecked")
                    Packet<? super ClientGamePacketListener> packet = (Packet<? super ClientGamePacketListener>)
                            toObject(frames.bytes(j), w, state, Protocols.CLIENTBOUND, frames.id(j));
                    subs.add(packet);
                    if (w.reach(frames.id(j)) == SPAWN) {
                        spawned = spawned == null ? new HashSet<>() : spawned;
                        spawned.add(frames.second(j));
                    }
                }
                out.add(new ClientboundBundlePacket(subs), false);
                i = end;
            }
            return out;
        }

        // A packet that goes to everyone near.
        private Object wide(Frames frames, int index, Wanted w, int id, SharedPackets shared, long now) {
            byte[] data = frames.data();
            int from = frames.start(index);
            int to = frames.end(index);
            int hash = SharedPackets.hash(data, from, to);
            SharedPackets.Known known = shared.find(data, from, to, hash, now);
            if (known != null) {
                if (FIXED.get(known.packet().getClass())) {
                    forClient.add(known.packet(), known.frame());
                }
                return known.packet();
            }
            byte[] bytes = frames.bytes(index);
            Packet<?> packet = toObject(bytes, w, Protocols.PLAY, Protocols.CLIENTBOUND, id);
            shared.keep(new SharedPackets.Known(bytes, hash, packet, now));
            return packet;
        }

        /** Notes a packet a plugin sends before its frames pass Rust. */
        void expect(Packet<?> packet, List<byte[]> frames) {
            sent.add(new Sent(packet, frames, System.nanoTime()));
        }

        /** Drops a noted packet Rust refused. */
        void forget(Packet<?> packet) {
            sent.removeIf(s -> s.packet == packet);
        }

        // The noted packet whose frames start here.
        private @Nullable Sent claim(Frames frames, int from) {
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

        private static boolean matches(List<byte[]> want, Frames frames, int from) {
            if (want.isEmpty() || want.size() > frames.count() - from) {
                return false;
            }
            for (int i = 0; i < want.size(); i++) {
                if (!frames.holds(from + i, want.get(i))) {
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

        // Follows the menu the client shows.
        private void track(int id, Frames frames, int index) {
            Protocols protocols = VanillaRuntime.protocols();
            if (id == protocols.clientClose) {
                menu(0);
            } else if (id == protocols.openScreen) {
                ByteBuf in = frames.view(index);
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

        // The index of the delimiter that closes a bundle within the batch.
        private static int closing(Frames frames, int open, Protocols.Table table) {
            for (int j = open + 1; j < frames.count(); j++) {
                if (frames.id(j) == table.delimiter) {
                    return j;
                }
            }
            return -1;
        }

        // A packet object for a wanted id that decodes whole.
        private Packet<?> toObject(byte[] bytes, Wanted w, int state, int dir, int id) {
            Protocols.Table table = w.protocols.table(state, dir);
            boolean[] want = w.ids[state][dir];
            if (id >= 0 && id < want.length && want[id] && table.codec != null) {
                RuntimeException broken = null;
                try {
                    ByteBuf in = Unpooled.wrappedBuffer(bytes);
                    Packet<?> packet = table.codec.decode(in);
                    if (!in.isReadable()) {
                        // Reflection cannot change a record.
                        if (FIXED.get(packet.getClass())) {
                            (dir == Protocols.CLIENTBOUND ? forClient : fromClient).add(packet, bytes);
                        }
                        return packet;
                    }
                } catch (RuntimeException e) {
                    broken = e;
                }
                if (dir == Protocols.SERVERBOUND) {
                    throw new DecoderException("Packet " + table.classes[id].getSimpleName() + " does not decode whole",
                            broken);
                }
            }
            PacketFlow flow = dir == Protocols.CLIENTBOUND ? PacketFlow.CLIENTBOUND : PacketFlow.SERVERBOUND;
            return new RawPacket(table.type(id, flow), id, bytes, table.terminal(id));
        }

        @Override
        public boolean clientFrames(Object msg, List<ByteBuf> out) {
            switch (msg) {
                case ByteBuf frame -> {
                    leaves(id(frame), frame);
                    out.add(frame);
                }
                case RawPacket raw -> {
                    ByteBuf frame = Frames.buffer(raw.frame(), 0, raw.frame().length);
                    leaves(raw.id(), frame);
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
                    byte[] bytes = FIXED.get(packet.getClass()) ? forClient.take(packet) : null;
                    ByteBuf frame = bytes != null ? Frames.buffer(bytes, 0, bytes.length)
                            : encode(VanillaRuntime.protocols().table(outEncode, Protocols.CLIENTBOUND), packet);
                    leaves(id(frame), frame);
                    out.add(frame);
                }
                default -> {
                    return false;
                }
            }
            return true;
        }

        // Follows a frame for the client.
        private void leaves(int id, ByteBuf frame) {
            int state = outEncode;
            LoginLink link = state == Protocols.LOGIN ? login : null;
            if (link != null) {
                link.toClient(type(state, Protocols.CLIENTBOUND, id), frame);
            }
            outEncode = advance(state, Protocols.CLIENTBOUND, id, frame);
        }

        @Override
        public @Nullable ByteBuf serverFrame(Object msg) {
            LoginLink link = inEncode == Protocols.LOGIN ? login : null;
            if (link != null && link.diverts(msg, serverType(msg))) {
                return null;
            }
            ByteBuf frame;
            if (msg instanceof ByteBuf b) {
                frame = b.retain();
            } else if (msg instanceof RawPacket raw) {
                frame = Unpooled.wrappedBuffer(raw.frame());
            } else if (msg instanceof Packet<?> packet) {
                byte[] bytes = FIXED.get(packet.getClass()) ? fromClient.take(packet) : null;
                frame = bytes != null ? Unpooled.wrappedBuffer(bytes)
                        : encode(VanillaRuntime.protocols().table(inEncode, Protocols.SERVERBOUND), packet);
            } else {
                return null;
            }
            int id = id(frame);
            if (link != null) {
                link.toServer(type(Protocols.LOGIN, Protocols.SERVERBOUND, id), frame);
            }
            int state = inEncode;
            inEncode = advance(state, Protocols.SERVERBOUND, id, frame);
            if (state == Protocols.HANDSHAKE && inEncode != state) {
                greet(frame);
            }
            return frame;
        }

        // The server answers in the protocol the client asked for.
        private void greet(ByteBuf handshake) {
            outEncode = inEncode;
            Connection c = connection;
            PlayerChannel channel = c == null ? null : c.playerChannel();
            if (channel != null && inEncode == Protocols.LOGIN) {
                login = new LoginLink(c, channel, intent(handshake) == TRANSFER);
            }
        }

        private static @Nullable Class<?> serverType(Object msg) {
            return switch (msg) {
                case RawPacket raw -> type(Protocols.LOGIN, Protocols.SERVERBOUND, raw.id());
                case ByteBuf frame -> type(Protocols.LOGIN, Protocols.SERVERBOUND, id(frame));
                default -> msg.getClass();
            };
        }

        private static @Nullable Class<?> type(int state, int dir, int id) {
            Class<?>[] classes = VanillaRuntime.protocols().table(state, dir).classes;
            return id >= 0 && id < classes.length ? classes[id] : null;
        }

        /** Returns the login of this connection. */
        @Nullable LoginLink login() {
            return login;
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
