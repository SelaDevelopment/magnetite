package dev.magnetite.bridge.net;

import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.AbstractChannel;
import io.netty.channel.Channel;
import io.netty.channel.ChannelConfig;
import io.netty.channel.ChannelDuplexHandler;
import io.netty.channel.ChannelHandler;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelMetadata;
import io.netty.channel.ChannelOutboundBuffer;
import io.netty.channel.ChannelPipeline;
import io.netty.channel.ChannelPromise;
import io.netty.channel.DefaultChannelConfig;
import io.netty.channel.EventLoop;
import io.netty.util.AbstractReferenceCounted;
import io.netty.util.ReferenceCountUtil;
import io.papermc.paper.network.ConnectionEvent;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Queue;
import java.util.Set;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.network.Connection;
import org.jspecify.annotations.Nullable;

/** The Netty channel of one player connection. */
public final class PlayerChannel extends AbstractChannel {

    /** Handler names of a new vanilla server connection. */
    public static final List<String> INITIAL_NAMES = List.of(
            "timeout", "legacy_query", "splitter", "decoder", "prepender", "outbound_config", "hackfix",
            "packet_handler");

    /** Every handler name a vanilla connection uses at some point. */
    public static final Set<String> VANILLA_NAMES = Set.of(
            "timeout", "legacy_query", "splitter", "decoder", "inbound_config", "bundler", "prepender", "encoder",
            "outbound_config", "unbundler", "hackfix", "packet_handler", "decompress", "compress", "decrypt",
            "encrypt");

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final ChannelMetadata METADATA = new ChannelMetadata(false, 16);
    // Closes a faulted channel even when the disconnect never comes.
    private static final long FAULT_GRACE_SECONDS = 10;
    // Rust learns of finished batches from the client once there are this many of them or of their bytes.
    private static final int TAKEN_BATCHES = 256;
    private static final int TAKEN_BYTES = 64 * 1024;

    private final long connection;
    private final InetSocketAddress remote;
    private final InetSocketAddress local;
    private final FrameSink sink;
    private final ChannelConfig config;
    private final int player;
    private final AtomicBoolean passive;
    private final PacketLayer.@Nullable Session session;
    private final @Nullable WatchedPipeline watched;
    private volatile boolean open = true;
    private volatile boolean quiet;
    private volatile boolean faulted;
    private volatile boolean playing;
    private boolean confirms;
    private volatile @Nullable ConnectionHandler packetHandler;
    // Batches and events on their way over the Server thread.
    private final AtomicInteger waiting = new AtomicInteger();
    // Batches Rust sent and those that left. Only the event loop uses these.
    private long arrived;
    private long left;
    // The batch with the login packet. Nothing goes to the client before it.
    private long first;
    // Set while a batch from Rust passes.
    private boolean passing;
    // What plugins wrote while batches from Rust were ahead of it.
    private final Queue<Late> late = new ArrayDeque<>();
    // Batches from the client that Rust does not know of yet. Only the event loop uses these.
    private int takenBatches;
    private int takenBytes;

    /** Creates the channel. It still has to be registered with an event loop. */
    public PlayerChannel(long connection, InetSocketAddress remote, InetSocketAddress local, FrameSink sink) {
        this(connection, remote, local, sink, -1);
    }

    /** Creates the passive channel of a player in the play phase. */
    public PlayerChannel(long connection, InetSocketAddress remote, InetSocketAddress local, FrameSink sink, int player) {
        super(null);
        this.connection = connection;
        this.remote = remote;
        this.local = local;
        this.sink = sink;
        this.config = new DefaultChannelConfig(this);
        this.player = player;
        this.passive = new AtomicBoolean(player >= 0);
        this.playing = player >= 0;
        PacketLayer layer = PlayerChannels.layer();
        this.session = layer != null ? layer.session(player >= 0) : null;
        this.watched = new WatchedPipeline(super.pipeline(), this::handlerAdded);
    }

    /** Returns the pipeline. */
    @Override
    public ChannelPipeline pipeline() {
        WatchedPipeline w = watched;
        return w != null ? w : super.pipeline();
    }

    // The Netty pipeline itself.
    private ChannelPipeline real() {
        return super.pipeline();
    }

    /** Tells whether the frames of this channel still bypass Java. */
    public boolean isPassive() {
        return passive.get();
    }

    /** Returns the entity id of the player of a passive channel. */
    public int player() {
        return player;
    }

    // A plugin added a handler.
    private void handlerAdded(@Nullable String name) {
        if ((name == null || !VANILLA_NAMES.contains(name)) && open && passive.compareAndSet(true, false)) {
            PlayerChannels.hookLate(this);
        }
        if (!playing && isRegistered()) {
            onLoop(this::takeCiphers);
        }
    }

    private void onLoop(Runnable task) {
        if (eventLoop().inEventLoop()) {
            task.run();
        } else {
            eventLoop().execute(task);
        }
    }

    /** Returns the Rust connection id. */
    public long connection() {
        return connection;
    }

    /** Returns the connection object at the end of the pipeline. */
    public @Nullable ConnectionHandler packetHandler() {
        return packetHandler;
    }

    /** Returns the codec state. */
    public PacketLayer.@Nullable Session session() {
        return session;
    }

    /** Returns where frames and signals of this channel go. */
    FrameSink sink() {
        return sink;
    }

    /** Adds the vanilla handlers of a new server connection. */
    ConnectionHandler addVanillaHandlers() {
        return addHandlers(INITIAL_NAMES);
    }

    /** Adds the vanilla handlers of a connection in the play phase. */
    ConnectionHandler addPlayHandlers(boolean compressed, boolean encrypted) {
        List<String> names = new ArrayList<>();
        names.add("timeout");
        if (encrypted) {
            names.add("decrypt");
        }
        names.add("splitter");
        if (compressed) {
            names.add("decompress");
        }
        names.add("decoder");
        if (encrypted) {
            names.add("encrypt");
        }
        names.add("prepender");
        if (compressed) {
            names.add("compress");
        }
        names.add("encoder");
        names.add("packet_handler");
        return addHandlers(names);
    }

    private ConnectionHandler addHandlers(List<String> names) {
        ChannelPipeline pipeline = real();
        PacketLayer layer = PlayerChannels.layer();
        // Without Mojang's server jar the connection is a Minecraft-free stand in of the same name.
        ConnectionHandler handler = layer != null ? layer.packetHandler(this) : new Connection(this);
        for (String name : names) {
            pipeline.addLast(name, switch (name) {
                case "packet_handler" -> handler;
                case "decoder" -> session != null ? session.decoder() : new PacketCodec.Decoder();
                case "encoder" -> encoder();
                case "outbound_config" -> new PacketCodec.Encoder();
                case "prepender" -> playing ? new VanillaHandler() : new Prepender();
                default -> new VanillaHandler();
            });
        }
        // Plugins read this right after join.
        packetHandler = handler;
        return handler;
    }

    /** Marks that play packets follow in both directions. */
    void enterPlay() {
        playing = true;
        first = arrived + 1;
        if (session != null) {
            session.enterPlay();
            session.align(real());
        }
    }

    private ChannelHandler encoder() {
        return session != null ? session.encoder() : new PacketCodec.Encoder();
    }

    /** Tells whether a plugin put its own channel on the connection. */
    public boolean isWrapped() {
        return packetHandler instanceof Connection c && c.channel != null && c.channel != this;
    }

    /** Tells whether a plugin added a handler to the pipeline. */
    public boolean isHooked() {
        for (String name : real().toMap().keySet()) {
            if (!VANILLA_NAMES.contains(name)) {
                return true;
            }
        }
        return false;
    }

    /** Runs a batch from the client through the pipeline. Call it on the event loop. */
    void fromClient(Frames frames) {
        try {
            read(frames.buffers());
        } finally {
            taken(frames.data().length);
        }
    }

    // Tells Rust from time to time how many batches from the client are done.
    private void taken(int bytes) {
        takenBatches++;
        takenBytes += bytes;
        if (takenBatches >= TAKEN_BATCHES || takenBytes >= TAKEN_BYTES) {
            int count = takenBatches;
            takenBatches = 0;
            takenBytes = 0;
            sink.emit(connection, FrameSink.TAKEN, count, List.of());
        }
    }

    private void read(List<ByteBuf> frames) {
        if (!open || faulted) {
            frames.forEach(ReferenceCountUtil::release);
            return;
        }
        ChannelPipeline pipeline = real();
        takeCiphers();
        for (ByteBuf frame : frames) {
            // A fault stops reading.
            if (faulted || !open) {
                frame.release();
            } else {
                pipeline.fireChannelRead(frame);
                takeCiphers();
            }
        }
        pipeline.fireChannelReadComplete();
    }

    /** Runs frames for the client through the pipeline from the packet handler on. */
    void toClient(Frames frames) {
        arrived++;
        boolean waits = false;
        try {
            waits = open && passes(frames);
        } finally {
            if (!waits) {
                handled();
            }
        }
    }

    // Tells Rust that a batch for the client is done and lets go of what waited for it.
    private void handled() {
        left++;
        if (!late.isEmpty()) {
            sendLate();
        }
        sink.emit(connection, FrameSink.HANDLED, 1, List.of());
    }

    private void sendLate() {
        List<ByteBuf> frames = new ArrayList<>();
        List<Late> gone = new ArrayList<>();
        for (Late next = late.peek(); next != null && next.after <= left; next = late.peek()) {
            frames.addAll(next.frames);
            gone.add(late.remove());
        }
        if (!frames.isEmpty() && open) {
            sink.emit(connection, FrameSink.TO_CLIENT, 0, frames);
        }
        gone.forEach(Late::release);
    }

    // Runs frames through the pipeline. True when some wait for the Server thread.
    private boolean passes(Frames frames) {
        ChannelPipeline pipeline = real();
        // Vanilla swaps the unconfigured handler for the encoder once a protocol is set.
        if (pipeline.get("encoder") == null && pipeline.get("outbound_config") != null) {
            pipeline.replace("outbound_config", "encoder", encoder());
        }
        if (session != null && (waiting.get() > 0 || isWrapped() && session.inPlay())) {
            Channel target = target();
            List<Object> steps = steps(target, session.forClient(frames, true));
            if (waiting.get() == 0 && steps.size() == 1 && steps.get(0) instanceof WideRun run) {
                run.run();
                flush();
                return false;
            }
            waiting.incrementAndGet();
            PlayerChannels.onServerThread(() -> sendThroughConnection(target, steps));
            return true;
        }
        ChannelHandlerContext start = pipeline.context("packet_handler");
        if (start == null) {
            start = pipeline.context("encoder");
        }
        boolean objects = start != null && objectsBefore(pipeline.names());
        Batch batch = session != null ? session.forClient(frames, objects) : frames.batch();
        // A failed write reaches the handlers as an exception.
        ChannelPromise failures = voidPromise();
        ChannelHandlerContext from = start;
        inPlace(() -> {
            for (int i = 0; i < batch.count(); i++) {
                if (from != null) {
                    from.write(batch.packet(i), failures);
                } else {
                    pipeline.write(batch.packet(i), failures);
                }
            }
        });
        if (start != null) {
            start.flush();
        } else {
            pipeline.flush();
        }
        return false;
    }

    // Runs writes of a batch from Rust. What plugins write meanwhile stays in line with it.
    private void inPlace(Runnable writes) {
        boolean before = passing;
        passing = true;
        try {
            writes.run();
        } finally {
            passing = before;
        }
    }

    // The channel on the connection.
    private Channel target() {
        return packetHandler instanceof Connection c && c.channel != null ? c.channel : this;
    }

    // Groups the packets that need no Server thread.
    private List<Object> steps(Channel target, Batch batch) {
        List<Object> steps = new ArrayList<>();
        int at = 0;
        while (at < batch.count()) {
            if (!batch.isWide(at)) {
                steps.add(batch.packet(at++));
                continue;
            }
            int from = at;
            while (at < batch.count() && batch.isWide(at)) {
                at++;
            }
            steps.add(new WideRun(this, target, batch, from, at));
        }
        return steps;
    }

    // Sends packets through the channel on the connection.
    private void sendThroughConnection(Channel target, List<Object> steps) {
        try {
            for (Object step : steps) {
                send(target, step);
            }
            eventLoop().execute(() -> {
                waiting.decrementAndGet();
                try {
                    flush();
                } finally {
                    handled();
                }
            });
        } catch (RejectedExecutionException e) {
            // The event loops stopped with the server.
        }
    }

    // A plugin that fails on one packet still gets the next ones.
    private void send(Channel target, Object step) {
        if (step instanceof WideRun run) {
            eventLoop().execute(run);
            return;
        }
        try {
            target.eventLoop().execute(new SendTask(this, target, step));
        } catch (RejectedExecutionException e) {
            throw e;
        } catch (RuntimeException e) {
            LOGGER.log(Level.WARNING, "Could not send a packet through a plugin channel", e);
        }
    }

    /** Runs a connection event after the packets before it. Call it on the event loop. */
    void inOrder(Runnable event) {
        if (waiting.get() == 0) {
            event.run();
            return;
        }
        waiting.incrementAndGet();
        PlayerChannels.onServerThread(() -> {
            try {
                eventLoop().execute(() -> {
                    waiting.decrementAndGet();
                    event.run();
                });
            } catch (RejectedExecutionException e) {
                // The event loops stopped with the server.
            }
        });
    }

    // True when a plugin handler sits before the encoder.
    private static boolean objectsBefore(List<String> names) {
        int handler = names.indexOf("packet_handler");
        int encoder = Math.max(names.indexOf("encoder"), names.indexOf("outbound_config"));
        if (handler < 0 || encoder < 0) {
            return false;
        }
        for (int i = encoder + 1; i < handler; i++) {
            if (!VANILLA_NAMES.contains(names.get(i))) {
                return true;
            }
        }
        return false;
    }

    /** Adds or removes the vanilla compression handlers and tells plugins. */
    void compression(int threshold) {
        ChannelPipeline pipeline = real();
        if (threshold >= 0) {
            if (pipeline.get("decompress") == null && pipeline.get("splitter") != null) {
                pipeline.addAfter("splitter", "decompress", new VanillaHandler());
            }
            if (pipeline.get("compress") == null && pipeline.get("prepender") != null) {
                pipeline.addAfter("prepender", "compress", new VanillaHandler());
            }
            pipeline.fireUserEventTriggered(ConnectionEvent.COMPRESSION_THRESHOLD_SET);
        } else {
            if (pipeline.get("decompress") != null) {
                pipeline.remove("decompress");
            }
            if (pipeline.get("compress") != null) {
                pipeline.remove("compress");
            }
            pipeline.fireUserEventTriggered(ConnectionEvent.COMPRESSION_DISABLED);
        }
        sink.emit(connection, FrameSink.COMPRESSION, threshold, List.of());
    }

    /** Adds the vanilla cipher handlers. Call it on the event loop after the key packet. */
    void encryption() {
        addCipherHandlers();
        sink.emit(connection, FrameSink.ENCRYPTION, 0, List.of());
    }

    /** Adds the vanilla cipher handlers with the next packet from the client. */
    void awaitConfirm() {
        confirms = true;
    }

    private void addCipherHandlers() {
        ChannelPipeline pipeline = real();
        if (pipeline.get("decrypt") == null && pipeline.get("splitter") != null) {
            pipeline.addBefore("splitter", "decrypt", new VanillaHandler());
        }
        if (pipeline.get("encrypt") == null && pipeline.get("prepender") != null) {
            pipeline.addBefore("prepender", "encrypt", new VanillaHandler());
        }
    }

    /** Encrypts one direction from here on with a key a plugin agreed on with the client. */
    public void encrypt(StreamKey key) {
        if (playing) {
            throw new IllegalStateException("Encryption only starts during a login");
        }
        boolean out = key.forClient();
        real().addBefore(out ? "prepender" : "splitter", out ? "encrypt" : "decrypt", new VanillaHandler());
        onLoop(() -> switchTo(key));
    }

    /** Tells whether both directions are encrypted or about to be. */
    public boolean isEncrypted() {
        return real().get("decrypt") != null && real().get("encrypt") != null;
    }

    // Rust runs the ciphers that plugins put in front of the packets.
    private void takeCiphers() {
        if (playing || faulted) {
            return;
        }
        boolean splitter = false;
        boolean prepender = false;
        for (Map.Entry<String, ChannelHandler> entry : real()) {
            splitter |= entry.getKey().equals("splitter");
            prepender |= entry.getKey().equals("prepender");
            if (splitter && prepender) {
                return;
            }
            try {
                List<StreamKey> keys = StreamKey.in(entry.getValue());
                if (!keys.isEmpty()) {
                    real().replace(entry.getValue(), entry.getKey(), new VanillaHandler());
                    keys.forEach(this::switchTo);
                }
            } catch (IllegalArgumentException e) {
                fault(real().firstContext(), e);
                return;
            }
        }
    }

    // Tells Rust that everything after the frames so far needs this key.
    private void switchTo(StreamKey key) {
        if (!open || faulted) {
            return;
        }
        // What plugins wrote before leaves without it.
        unsafe().flush();
        sink.emit(connection, FrameSink.KEY, key.forClient() ? 1 : 0,
                List.of(Unpooled.wrappedBuffer(key.key()), Unpooled.wrappedBuffer(key.iv())));
    }

    /** Tells Rust what plugins settled about the login. Call it on the event loop. */
    public void login(int flags, @Nullable InetSocketAddress player, byte[] profile) {
        takeCiphers();
        if (!open || faulted) {
            return;
        }
        ByteBuf address = Unpooled.buffer();
        if (player != null) {
            address.writeBytes(player.getAddress().getAddress()).writeShort(player.getPort());
        }
        sink.emit(connection, FrameSink.LOGIN, flags, List.of(address, Unpooled.wrappedBuffer(profile)));
    }

    /** Hands a frame that passed the pipeline to Rust and releases it. Call it on the event loop. */
    public void toServer(Object msg) {
        takeCiphers();
        try {
            if (!open || faulted) {
                return;
            }
            if (confirms) {
                confirms = false;
                addCipherHandlers();
            }
            if (session == null && msg instanceof ByteBuf frame) {
                sink.emit(connection, FrameSink.TO_SERVER, 0, List.of(frame));
            } else if (session != null) {
                ByteBuf frame = session.serverFrame(msg);
                if (frame != null) {
                    try {
                        sink.emit(connection, FrameSink.TO_SERVER, 0, List.of(frame));
                    } finally {
                        frame.release();
                    }
                }
            }
        } finally {
            ReferenceCountUtil.release(msg);
        }
    }

    /** Handles an error that reached the packet handler. */
    void fault(ChannelHandlerContext ctx, Throwable cause) {
        // Writes that fail after the close are expected.
        if (!open) {
            return;
        }
        LOGGER.log(Level.FINE, "Pipeline error of " + remote, cause);
        if (faulted) {
            // A second fault closes at once.
            ctx.close();
            return;
        }
        faulted = true;
        LOGGER.warning("Disconnecting " + remote + " after a pipeline error, " + cause);
        // Reading stops and Rust sends the disconnect packet.
        ByteBuf text = Unpooled.copiedBuffer(cause.toString(), StandardCharsets.UTF_8);
        try {
            sink.emit(connection, FrameSink.FAULT, 0, List.of(text));
        } finally {
            text.release();
        }
        ctx.channel().eventLoop().schedule(() -> ctx.close(), FAULT_GRACE_SECONDS, TimeUnit.SECONDS);
    }

    /** Closes the channel without telling Rust. */
    void closeQuietly() {
        quiet = true;
        close();
    }

    @Override
    public ChannelConfig config() {
        return config;
    }

    @Override
    public boolean isOpen() {
        return open;
    }

    @Override
    public boolean isActive() {
        return open;
    }

    @Override
    public ChannelMetadata metadata() {
        return METADATA;
    }

    @Override
    public InetSocketAddress localAddress() {
        return local;
    }

    @Override
    public InetSocketAddress remoteAddress() {
        return remote;
    }

    @Override
    protected AbstractUnsafe newUnsafe() {
        return new PlayerUnsafe();
    }

    @Override
    protected boolean isCompatible(EventLoop loop) {
        return true;
    }

    @Override
    protected SocketAddress localAddress0() {
        return local;
    }

    @Override
    protected SocketAddress remoteAddress0() {
        return remote;
    }

    @Override
    protected void doBind(SocketAddress localAddress) {
        // Rust owns the listener.
    }

    @Override
    protected void doDisconnect() {
        doClose();
    }

    @Override
    protected void doClose() {
        if (!open) {
            return;
        }
        open = false;
        late.forEach(Late::release);
        late.clear();
        if (!quiet) {
            sink.emit(connection, FrameSink.CLOSED, 0, List.of());
        }
    }

    @Override
    protected void doBeginRead() {
        // Rust pushes frames.
    }

    @Override
    protected Object filterOutboundMessage(Object msg) {
        // A packet object written past the encoder still goes out in its network form.
        List<ByteBuf> frames = msg instanceof ByteBuf frame ? List.of(frame) : PacketCodec.toFrames(msg, session);
        long ahead = Math.max(arrived, first);
        if (!passing && ahead > left) {
            return new Late(ahead, frames);
        }
        return frames.size() == 1 ? frames.get(0) : frames;
    }

    @Override
    protected void doWrite(ChannelOutboundBuffer in) throws Exception {
        // Listeners of the removed messages may write more.
        for (int count = in.size(); count > 0; count = in.size()) {
            List<ByteBuf> frames = new ArrayList<>(count);
            in.forEachFlushedMessage(msg -> {
                if (msg instanceof Late l) {
                    if (l.after > left) {
                        l.retain();
                        late.add(l);
                    } else {
                        frames.addAll(l.frames);
                    }
                } else if (msg instanceof List<?> many) {
                    for (Object f : many) {
                        frames.add((ByteBuf) f);
                    }
                } else {
                    frames.add((ByteBuf) msg);
                }
                return true;
            });
            // A listener may close the channel once its message is removed.
            if (!frames.isEmpty() && open) {
                sink.emit(connection, FrameSink.TO_CLIENT, 0, frames);
            }
            for (int left = count; left > 0; left--) {
                in.remove();
            }
        }
    }

    @Override
    public String toString() {
        return "PlayerChannel[" + connection + ", " + remote + "]";
    }

    /** Rust owns the socket. */
    private final class PlayerUnsafe extends AbstractUnsafe {
        @Override
        public void connect(SocketAddress remoteAddress, @Nullable SocketAddress localAddress, ChannelPromise promise) {
            safeSetFailure(promise, new UnsupportedOperationException("Player channels are already connected"));
        }
    }

    /** Writes one packet. Plugins find the packet in its field and may swap it. */
    private static final class SendTask implements Runnable {
        private final PlayerChannel channel;
        private final Channel target;
        private Object packet;

        SendTask(PlayerChannel channel, Channel target, Object packet) {
            this.channel = channel;
            this.target = target;
            this.packet = packet;
        }

        @Override
        public void run() {
            channel.inPlace(() -> target.write(packet, target.voidPromise()));
        }
    }

    /** Writes packets that go to everyone near. */
    private record WideRun(PlayerChannel channel, Channel target, Batch batch, int from, int to) implements Runnable {
        @Override
        public void run() {
            ChannelPromise failures = target.voidPromise();
            channel.inPlace(() -> {
                for (int i = from; i < to; i++) {
                    target.write(batch.packet(i), failures);
                }
            });
        }
    }

    /** Frames a plugin wrote with the batch from Rust they come after. */
    private static final class Late extends AbstractReferenceCounted {
        private final long after;
        private final List<ByteBuf> frames;

        Late(long after, List<ByteBuf> frames) {
            this.after = after;
            this.frames = frames;
        }

        @Override
        public Late touch(Object hint) {
            return this;
        }

        @Override
        protected void deallocate() {
            frames.forEach(ByteBuf::release);
        }
    }

    /** Looks for ciphers in front of it before a packet leaves. */
    private static final class Prepender extends ChannelDuplexHandler {
        @Override
        public void write(ChannelHandlerContext ctx, Object msg, ChannelPromise promise) {
            if (ctx.channel() instanceof PlayerChannel channel) {
                channel.takeCiphers();
            }
            ctx.write(msg, promise);
        }
    }

    /** A vanilla handler name with nothing behind it. */
    static final class VanillaHandler extends ChannelDuplexHandler {
    }
}
