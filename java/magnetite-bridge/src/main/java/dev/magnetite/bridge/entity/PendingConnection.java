package dev.magnetite.bridge.entity;

import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.net.PlayerChannels;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.connection.PaperCommonConnection;
import io.papermc.paper.connection.ReadablePlayerCookieConnection;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.text.Component;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.jspecify.annotations.Nullable;

/** A connection whose player has not joined. */
abstract class PendingConnection extends PaperCommonConnection<ServerCommonPacketListenerImpl>
        implements ReadablePlayerCookieConnection {

    private static final int ASK_COOKIE = 3;
    private static final int KICK = 4;
    // Kind of the answer that carries a plugin message.
    private static final int PLUGIN_MESSAGE = 4;

    private static final Map<Integer, PendingConnection> OPEN = new ConcurrentHashMap<>();

    final Caller caller;
    private final Map<String, CompletableFuture<byte @Nullable []>> cookies = new ConcurrentHashMap<>();

    PendingConnection(Caller caller) {
        super(PlayerChannels.pending(caller.pipe(), caller.profile()));
        this.caller = caller;
    }

    /** Who connects and from where. */
    record Caller(int id, MagnetitePlayerProfile profile, InetSocketAddress client, InetSocketAddress socket,
            @Nullable InetSocketAddress proxy, String host, boolean transferred, MagnetitePlayerProfile claimed,
            long pipe) {

        static Caller read(Wire.Reader in) {
            return new Caller(in.i32(), PlayerProfiles.readProfile(in), known(in), known(in),
                    PlayerProfiles.readAddress(in), in.text(), in.i32() != 0, claimed(in), in.i64());
        }

        private static MagnetitePlayerProfile claimed(Wire.Reader in) {
            String name = in.text();
            return MagnetitePlayerProfile.of(new UUID(in.i64(), in.i64()), name);
        }

        private static InetSocketAddress known(Wire.Reader in) {
            InetSocketAddress address = PlayerProfiles.readAddress(in);
            return address != null ? address : new InetSocketAddress(InetAddress.getLoopbackAddress(), 0);
        }
    }

    /** Returns the open connection of an id. */
    static @Nullable PendingConnection of(int id) {
        return OPEN.get(id);
    }

    /** Makes a connection the current one of its id. */
    static <C extends PendingConnection> C begin(C connection) {
        PendingConnection before = OPEN.put(connection.caller.id(), connection);
        if (before != null) {
            before.forgetCookies();
        }
        return connection;
    }

    /** Hands an answer of a client to its connection. */
    public static void answer(Wire.Reader in, ConfiguringConnection.Listener listener) {
        PendingConnection connection = OPEN.get(in.i32());
        int kind = in.i32();
        if (kind == PLUGIN_MESSAGE) {
            ConfiguringConnection now = ConfiguringConnection.open(in);
            listener.message(now, in.text(), in.bytes());
            return;
        }
        if (connection == null) {
            return;
        }
        switch (kind) {
            case 0 -> connection.packAnswer(new UUID(in.i64(), in.i64()), in.i32());
            case 1 -> {
                CompletableFuture<byte @Nullable []> waiting = connection.cookies.remove(in.text());
                byte[] value = in.i32() != 0 ? in.bytes() : null;
                if (waiting != null) {
                    waiting.complete(value);
                }
            }
            case 3 -> {
                String name = in.text();
                boolean filled = in.i32() != 0;
                String snbt = filled ? in.text() : null;
                byte[] nbt = filled ? in.bytes() : null;
                if (connection instanceof ConfiguringConnection c) {
                    listener.click(c, name, snbt, nbt);
                }
            }
            default -> {
                OPEN.remove(connection.caller.id());
                connection.forgetCookies();
            }
        }
    }

    /** Takes the answer to a resource pack. */
    void packAnswer(UUID pack, int action) {
    }

    private void forgetCookies() {
        for (CompletableFuture<byte @Nullable []> waiting : cookies.values()) {
            waiting.completeExceptionally(new IllegalStateException("The phase of the connection ended"));
        }
        cookies.clear();
    }

    /** Sends an order for this connection to Rust. */
    final boolean order(int sub, Wire.Writer rest) {
        Wire.Writer w = new Wire.Writer().i32(caller.id()).i32(sub).raw(rest.toBytes());
        HostCall.Result result = HostCall.call(HostCall.CONFIGURING, 0, w.toBytes());
        return result.ok() && result.reader().i32() != 0;
    }

    @Override
    public void disconnect(Component reason) {
        order(KICK, new Wire.Writer().text(Text.toJson(reason)));
    }

    @Override
    public boolean isConnected() {
        return OPEN.containsKey(caller.id());
    }

    @Override
    public boolean isTransferred() {
        return caller.transferred();
    }

    @Override
    public InetSocketAddress getAddress() {
        return caller.socket();
    }

    @Override
    public InetSocketAddress getClientAddress() {
        return caller.client();
    }

    @Override
    public @Nullable InetSocketAddress getVirtualHost() {
        return MagnetitePlayer.virtualHost(caller.host(), Bukkit.getPort());
    }

    @Override
    public @Nullable InetSocketAddress getHAProxyAddress() {
        return caller.proxy();
    }

    @Override
    public CompletableFuture<byte @Nullable []> retrieveCookie(NamespacedKey key) {
        String name = key.asString();
        CompletableFuture<byte @Nullable []> fresh = new CompletableFuture<>();
        CompletableFuture<byte @Nullable []> waiting = cookies.putIfAbsent(name, fresh);
        if (waiting != null) {
            return waiting;
        }
        if (!order(ASK_COOKIE, new Wire.Writer().text(name))) {
            cookies.remove(name);
            fresh.completeExceptionally(new IllegalStateException("Cannot request a cookie from "
                    + caller.profile().getName()));
        }
        return fresh;
    }
}
