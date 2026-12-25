package dev.magnetite.bridge.net;

import static java.lang.foreign.ValueLayout.JAVA_BYTE;

import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.EventLoopGroup;
import io.netty.channel.MultiThreadIoEventLoopGroup;
import io.netty.util.ReferenceCountUtil;
import io.netty.util.ResourceLeakDetector;
import io.netty.util.concurrent.FastThreadLocalThread;
import io.papermc.paper.network.ChannelInitializeListenerHolder;
import java.lang.foreign.MemorySegment;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.UnknownHostException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.Queue;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentLinkedQueue;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.logging.Level;
import java.util.logging.Logger;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import org.bukkit.Bukkit;
import org.bukkit.craftbukkit.entity.CraftPlayer;
import org.jspecify.annotations.Nullable;

/** The player channels. */
public final class PlayerChannels {

    /** Direction of frames from the client. */
    public static final int FROM_CLIENT = 0;
    /** Direction of frames for the client. */
    public static final int FOR_CLIENT = 1;
    /** The server closes the connection. */
    public static final int EVENT_CLOSE = 0;
    /** Compression starts with the threshold as value. */
    public static final int EVENT_COMPRESSION = 1;
    /** Encryption starts. */
    public static final int EVENT_ENCRYPTION = 2;
    /** The play phase starts after the frames sent before. */
    public static final int EVENT_PLAY = 3;
    /** The next packet from the client confirms the encryption. */
    public static final int EVENT_CONFIRM = 4;
    /** The host call for the pipeline of a player connection. */
    public static final int PLAYER_PIPELINE = 161;
    /** The host call that says packets wait for the Server thread. */
    public static final int PACKETS_WAIT = 165;

    /** Switches the connection of a player to pass through its channel. */
    @FunctionalInterface
    public interface Hooker {
        /** Asks Rust to route the frames of a player through its channel from the next packet. */
        boolean hook(int player);
    }

    private static final Logger LOGGER = Logger.getLogger("Magnetite");
    private static final Map<Long, PlayerChannel> CHANNELS = new ConcurrentHashMap<>();
    private static final Map<UUID, PlayerChannel> BY_PLAYER = new ConcurrentHashMap<>();
    private static final List<ConnectionHandler> CONNECTIONS = Collections.synchronizedList(new ArrayList<>());
    private static final Object GROUP_LOCK = new Object();
    private static volatile @Nullable EventLoopGroup group;
    private static volatile @Nullable ListenerChannel listener;
    private static volatile @Nullable ChannelFuture listening;
    private static volatile FrameSink sink = NativeSink::emitFrames;
    private static volatile Hooker hooker = PlayerChannels::hookNative;
    private static volatile @Nullable PacketLayer layer;
    private static final Queue<Runnable> WAITING = new ConcurrentLinkedQueue<>();
    // Tasks in the queue. Counting the queue itself walks through all of it.
    private static final AtomicInteger WAITS = new AtomicInteger();
    private static final AtomicBoolean TOLD = new AtomicBoolean();
    static volatile boolean stopped;

    private PlayerChannels() {
    }

    // Queues work that plugins expect on the Server thread and tells Rust to look for it before the next tick.
    static void onServerThread(Runnable task) {
        if (stopped) {
            task.run();
            return;
        }
        WAITING.add(task);
        WAITS.incrementAndGet();
        if (TOLD.compareAndSet(false, true) && HostCall.available()) {
            HostCall.call(PACKETS_WAIT, 0, new byte[0]);
        }
    }

    /** Sends the packets that wait for the Server thread. Server thread only. */
    public static void runWaiting() {
        TOLD.set(false);
        for (int left = WAITS.get(); left > 0; left--) {
            Runnable task = WAITING.poll();
            if (task == null) {
                return;
            }
            WAITS.decrementAndGet();
            try {
                task.run();
            } catch (RuntimeException e) {
                LOGGER.log(Level.WARNING, "Could not send packets through a plugin channel", e);
            }
        }
    }

    /** Sends what still waits. */
    public static void stopWaiting() {
        stopped = true;
        runWaiting();
    }

    /** Replaces where frames go. */
    public static void useSink(FrameSink target) {
        sink = target;
    }

    /** Replaces how passive channels switch. */
    public static void useHooker(Hooker target) {
        hooker = target;
    }

    /** Turns on Minecraft packet objects for channels made from now on. */
    public static void useLayer(@Nullable PacketLayer target) {
        layer = target;
    }

    /** Returns the installed packet layer. */
    public static @Nullable PacketLayer layer() {
        return layer;
    }

    private static boolean hookNative(int player) {
        Wire.Writer in = new Wire.Writer().i32(player).i32(1);
        HostCall.Result r = HostCall.call(PLAYER_PIPELINE, 0, in.toBytes());
        return r.ok();
    }

    // Plugin handlers never take time from the tick.
    private static void lowerThread() {
        try {
            HostCall.call(PLAYER_PIPELINE, 0, new Wire.Writer().i32(0).i32(2).toBytes());
        } catch (RuntimeException e) {
            LOGGER.log(Level.FINE, "Could not lower the priority of a network thread", e);
        }
    }

    /** Returns the listening channel. */
    public static ChannelFuture listen(InetSocketAddress local) {
        ChannelFuture done = listening;
        if (done != null) {
            return done;
        }
        synchronized (GROUP_LOCK) {
            done = listening;
            if (done == null) {
                ListenerChannel server = new ListenerChannel(local);
                server.pipeline().addLast(ListenerChannel.ACCEPTOR, new Acceptor());
                done = group().next().register(server).syncUninterruptibly();
                listener = server;
                listening = done;
            }
            return done;
        }
    }

    /** Returns the open connections. */
    public static List<ConnectionHandler> connections() {
        return CONNECTIONS;
    }

    /** Offers a new connection to plugins. */
    public static boolean open(long connection, InetSocketAddress remote, InetSocketAddress local) {
        ListenerChannel server = listener;
        boolean serverHooked = server != null && server.isOpen() && server.isHooked();
        if (!serverHooked && !ChannelInitializeListenerHolder.hasListeners()) {
            return false;
        }
        PlayerChannel channel = new PlayerChannel(connection, remote, local, sink);
        if (server == null || !server.isOpen()) {
            accept(channel);
            return true;
        }
        try {
            // The child channel passes the server pipeline unregistered.
            server.eventLoop().execute(() -> server.pipeline().fireChannelRead(channel));
        } catch (RejectedExecutionException e) {
            return false;
        }
        return true;
    }

    // Registers a new channel with the vanilla handlers.
    private static void accept(PlayerChannel channel) {
        FrameSink target = channel.sink();
        channel.pipeline().addLast(new ChannelInitializer<PlayerChannel>() {
            @Override
            protected void initChannel(PlayerChannel ch) {
                ConnectionHandler handler = ch.addVanillaHandlers();
                CONNECTIONS.add(handler);
                ch.closeFuture().addListener(closed -> CONNECTIONS.remove(handler));
                ChannelInitializeListenerHolder.callListeners(ch);
            }
        });
        group().next().register(channel).addListener(done -> {
            if (!done.isSuccess()) {
                verdict(channel, target, false);
                return;
            }
            // Plugins may hook the pipeline in the later events.
            channel.eventLoop().execute(() -> verdict(channel, target, channel.isOpen() && channel.isHooked()));
        });
    }

    private static void verdict(PlayerChannel channel, FrameSink target, boolean hooked) {
        long connection = channel.connection();
        if (hooked) {
            CHANNELS.put(connection, channel);
            channel.closeFuture().addListener(closed -> CHANNELS.remove(connection, channel));
        } else {
            channel.closeQuietly();
        }
        target.emit(connection, FrameSink.OPENED, hooked ? 1 : 0, List.of());
    }

    /** Returns a hooked channel. */
    public static @Nullable PlayerChannel get(long connection) {
        return CHANNELS.get(connection);
    }

    /** Returns the hooked channel of an online player. */
    public static @Nullable PlayerChannel of(UUID player) {
        return BY_PLAYER.get(player);
    }

    /** Makes the Minecraft listener of a hooked connection whose player has not joined. */
    public static @Nullable ServerCommonPacketListenerImpl pending(long connection, PlayerProfile profile) {
        PacketLayer packets = layer;
        PlayerChannel channel = CHANNELS.get(connection);
        ConnectionHandler handler = channel == null ? null : channel.packetHandler();
        return packets == null || handler == null ? null : packets.pending(handler, profile);
    }

    /** Returns the Minecraft listener of a player in the game. */
    public static @Nullable ServerCommonPacketListenerImpl playing(CraftPlayer player) {
        PacketLayer packets = layer;
        return packets == null ? null : packets.playing(player);
    }

    /** Ties a player who logs in to the channel of its connection. */
    public static @Nullable PlayerChannel bind(CraftPlayer player, int entityId) {
        if (!HostCall.available()) {
            return null;
        }
        HostCall.Result r = HostCall.call(PLAYER_PIPELINE, 0, new Wire.Writer().i32(entityId).i32(0).toBytes());
        if (!r.ok()) {
            return null;
        }
        Wire.Reader in = r.reader();
        long id = in.i64();
        boolean hooked = in.i32() != 0;
        boolean compressed = in.i32() >= 0;
        boolean encrypted = in.i32() != 0;
        PlayerChannel channel = hooked ? CHANNELS.get(id) : null;
        if (channel == null && !hooked) {
            InetSocketAddress remote = player.getAddress();
            channel = passive(id, remote != null ? remote : new InetSocketAddress(InetAddress.getLoopbackAddress(), 0),
                    entityId, compressed, encrypted);
        }
        ConnectionHandler handler = channel == null ? null : channel.packetHandler();
        if (channel == null || handler == null) {
            return null;
        }
        PacketLayer packets = layer;
        if (packets != null) {
            packets.bind(player, handler);
        }
        return channel;
    }

    /** Creates and registers the passive channel of a player in the play phase. */
    public static PlayerChannel passive(long id, InetSocketAddress remote, int player, boolean compressed, boolean encrypted) {
        InetSocketAddress local = new InetSocketAddress(Bukkit.getServer() == null ? 0 : Bukkit.getPort());
        PlayerChannel channel = new PlayerChannel(id, remote, local, sink, player);
        ConnectionHandler handler = channel.addPlayHandlers(compressed, encrypted);
        group().next().register(channel).syncUninterruptibly();
        CONNECTIONS.add(handler);
        channel.closeFuture().addListener(closed -> {
            CONNECTIONS.remove(handler);
            CHANNELS.remove(id, channel);
        });
        return channel;
    }

    /** Switches a passive channel to pass through after a plugin added a handler. */
    static void hookLate(PlayerChannel channel) {
        long id = channel.connection();
        CHANNELS.put(id, channel);
        boolean switched;
        try {
            switched = hooker.hook(channel.player());
        } catch (RuntimeException e) {
            switched = false;
        }
        if (!switched) {
            CHANNELS.remove(id, channel);
            LOGGER.fine("The connection of " + channel.remoteAddress() + " cannot pass through its channel");
        }
    }

    /** Makes a channel the one of a player who joined. */
    public static void put(UUID uuid, PlayerChannel channel) {
        PlayerChannel before = BY_PLAYER.put(uuid, channel);
        if (before != null && before != channel && before.isPassive()) {
            before.closeQuietly();
        }
        channel.closeFuture().addListener(closed -> BY_PLAYER.remove(uuid, channel));
    }

    /** Closes the passive channel of a player who left. */
    public static void unbind(UUID uuid, PlayerChannel channel) {
        BY_PLAYER.remove(uuid, channel);
        if (channel.isPassive()) {
            channel.closeQuietly();
        }
    }

    /** Queues frames from Rust on the channel event loop. */
    public static void frames(long connection, int direction, MemorySegment batch) {
        PlayerChannel channel = CHANNELS.get(connection);
        if (channel == null) {
            return;
        }
        byte[] data = batch.toArray(JAVA_BYTE);
        try {
            channel.eventLoop().execute(() -> {
                Frames frames = Frames.of(data);
                if (direction == FROM_CLIENT) {
                    channel.fromClient(frames.buffers());
                } else {
                    channel.toClient(frames);
                }
            });
        } catch (RejectedExecutionException e) {
            // The event loops stopped with the server.
        }
    }

    /** Queues a connection event on the channel event loop. */
    public static void event(long connection, int kind, long value) {
        PlayerChannel channel = CHANNELS.get(connection);
        if (channel == null) {
            return;
        }
        Runnable task = switch (kind) {
            case EVENT_CLOSE -> channel::close;
            case EVENT_COMPRESSION -> () -> channel.compression((int) Math.max(-1, Math.min(Integer.MAX_VALUE, value)));
            case EVENT_ENCRYPTION -> channel::encryption;
            case EVENT_PLAY -> channel::enterPlay;
            case EVENT_CONFIRM -> channel::awaitConfirm;
            default -> null;
        };
        if (task == null) {
            return;
        }
        try {
            channel.eventLoop().execute(() -> channel.inOrder(task));
        } catch (RejectedExecutionException e) {
            // The event loops stopped with the server.
        }
    }

    /** Reads an address written as the raw IP bytes then the port in two big endian bytes. */
    public static InetSocketAddress address(byte[] bytes) {
        int ip = bytes.length - 2;
        if (ip != 4 && ip != 16) {
            return new InetSocketAddress(InetAddress.getLoopbackAddress(), 0);
        }
        int port = ((bytes[ip] & 0xff) << 8) | (bytes[ip + 1] & 0xff);
        try {
            byte[] raw = new byte[ip];
            System.arraycopy(bytes, 0, raw, 0, ip);
            return new InetSocketAddress(InetAddress.getByAddress(raw), port);
        } catch (UnknownHostException e) {
            return new InetSocketAddress(InetAddress.getLoopbackAddress(), port);
        }
    }

    private static final class NetworkThread extends FastThreadLocalThread {
        NetworkThread(Runnable work, String name) {
            super(work, name);
        }
    }

    /** Tells whether the caller is an event loop of player connections. */
    public static boolean isNetworkThread() {
        return Thread.currentThread() instanceof NetworkThread;
    }

    private static EventLoopGroup group() {
        EventLoopGroup g = group;
        if (g != null) {
            return g;
        }
        synchronized (GROUP_LOCK) {
            g = group;
            if (g == null) {
                int threads = Math.max(2, Math.min(16, Runtime.getRuntime().availableProcessors() / 2));
                if (System.getProperty("io.netty.leakDetection.level") == null) {
                    ResourceLeakDetector.setLevel(ResourceLeakDetector.Level.DISABLED);
                }
                AtomicInteger count = new AtomicInteger();
                g = new MultiThreadIoEventLoopGroup(threads, run -> {
                    Thread t = new NetworkThread(() -> {
                        lowerThread();
                        run.run();
                    }, "Netty Server IO #" + count.getAndIncrement());
                    t.setDaemon(true);
                    return t;
                }, SleepyHandler.newFactory());
                group = g;
            }
            return g;
        }
    }

    /** The end of the listening pipeline. */
    private static final class Acceptor extends ChannelInboundHandlerAdapter {
        @Override
        public void channelRead(ChannelHandlerContext ctx, Object msg) {
            if (msg instanceof PlayerChannel child) {
                accept(child);
            } else {
                ReferenceCountUtil.release(msg);
            }
        }

        @Override
        public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
            LOGGER.log(Level.WARNING, "A listening channel handler failed", cause);
        }
    }
}
