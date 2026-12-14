package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.ClientOption;
import com.destroystokyo.paper.profile.PlayerProfile;
import dev.magnetite.bridge.Abi;
import dev.magnetite.bridge.HostCall;
import dev.magnetite.bridge.Wire;
import dev.magnetite.bridge.server.MagnetiteServerLinks;
import dev.magnetite.bridge.server.Text;
import io.papermc.paper.connection.PlayerConfigurationConnection;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ConcurrentHashMap;
import net.kyori.adventure.audience.Audience;
import net.kyori.adventure.resource.ResourcePackRequest;
import net.kyori.adventure.text.Component;
import org.bukkit.Bukkit;
import org.bukkit.NamespacedKey;
import org.bukkit.ServerLinks;
import org.bukkit.plugin.Plugin;
import org.bukkit.plugin.messaging.StandardMessenger;
import org.jspecify.annotations.Nullable;

/** A connection in the configuration phase, whose player has not joined yet. */
public final class ConfiguringConnection implements PlayerConfigurationConnection {

    private static final int UI = 0;
    private static final int TRANSFER = 1;
    private static final int STORE_COOKIE = 2;
    private static final int ASK_COOKIE = 3;
    private static final int KICK = 4;
    private static final int MESSAGE = 5;
    private static final int RESET_CHAT = 6;

    private static final int MAX_COOKIE = 5120;

    private static final Map<Integer, ConfiguringConnection> OPEN = new ConcurrentHashMap<>();

    private final int id;
    private final MagnetitePlayerProfile profile;
    private final InetSocketAddress address;
    private final @Nullable InetSocketAddress proxy;
    private final String host;
    private final boolean transferred;
    private final String brand;
    private final Map<ClientOption<?>, Object> options;
    private final PackAudience audience = new PackAudience();
    private final PlayerPacks packs = new PlayerPacks(audience, this::isConnected,
            (kind, record) -> order(UI, new Wire.Writer().i32(kind).bytes(record)));
    private final Map<String, CompletableFuture<byte @Nullable []>> cookies = new ConcurrentHashMap<>();
    private volatile boolean connected = true;

    private ConfiguringConnection(Wire.Reader in) {
        this.id = in.i32();
        this.profile = PlayerProfiles.readProfile(in);
        InetSocketAddress client = address(in);
        this.address = client == null ? new InetSocketAddress(InetAddress.getLoopbackAddress(), 0) : client;
        this.proxy = address(in);
        this.host = in.text();
        this.transferred = in.i32() != 0;
        this.brand = in.text();
        this.options = ClientOptions.all(in.text(), in.i32(), in.i32(), in.i32() != 0, in.i32(), in.i32(),
                in.i32() != 0, in.i32() != 0, in.i32());
    }

    /** Reads a connection that starts to wait for plugins. */
    public static ConfiguringConnection open(Wire.Reader in) {
        ConfiguringConnection connection = new ConfiguringConnection(in);
        OPEN.put(connection.id, connection);
        return connection;
    }

    /** Hands an answer of a client to its connection. */
    public static void answer(Wire.Reader in) {
        ConfiguringConnection connection = OPEN.get(in.i32());
        if (connection == null) {
            return;
        }
        switch (in.i32()) {
            case 0 -> connection.packs.answer(new UUID(in.i64(), in.i64()), in.i32());
            case 1 -> {
                CompletableFuture<byte @Nullable []> waiting = connection.cookies.remove(in.text());
                byte[] value = in.i32() != 0 ? in.bytes() : null;
                if (waiting != null) {
                    waiting.complete(value);
                }
            }
            default -> connection.close();
        }
    }

    // The player joined or left, so nothing reaches the client through this connection any more.
    private void close() {
        connected = false;
        OPEN.remove(id);
        for (CompletableFuture<byte @Nullable []> waiting : cookies.values()) {
            waiting.completeExceptionally(new IllegalStateException("The configuration phase ended"));
        }
        cookies.clear();
    }

    private static @Nullable InetSocketAddress address(Wire.Reader in) {
        return in.i32() == 0 ? null : new InetSocketAddress(InetAddress.ofLiteral(in.text()), in.i32());
    }

    private boolean order(int sub, Wire.Writer rest) {
        Wire.Writer w = new Wire.Writer().i32(id).i32(sub).raw(rest.toBytes());
        HostCall.Result result = HostCall.call(HostCall.CONFIGURING, 0, w.toBytes());
        return result.ok() && result.reader().i32() != 0;
    }

    @Override
    public Audience getAudience() {
        return audience;
    }

    @Override
    public PlayerProfile getProfile() {
        return profile.clone();
    }

    @Override
    public void clearChat() {
        order(RESET_CHAT, new Wire.Writer());
    }

    /** Does nothing, players only pass this phase while they join. */
    @Override
    public void completeReconfiguration() {
    }

    @Override
    public void disconnect(Component reason) {
        order(KICK, new Wire.Writer().text(Text.toJson(reason)));
    }

    @Override
    public boolean isConnected() {
        return connected;
    }

    @Override
    public boolean isTransferred() {
        return transferred;
    }

    @Override
    public InetSocketAddress getAddress() {
        return address;
    }

    @Override
    public InetSocketAddress getClientAddress() {
        return address;
    }

    @Override
    public @Nullable InetSocketAddress getVirtualHost() {
        return MagnetitePlayer.virtualHost(host, Bukkit.getPort());
    }

    @Override
    public @Nullable InetSocketAddress getHAProxyAddress() {
        return proxy;
    }

    @Override
    public void sendReportDetails(Map<String, String> details) {
        packs.reportDetails(details);
    }

    @Override
    public void sendLinks(ServerLinks links) {
        packs.links(links);
    }

    @Override
    public void transfer(String target, int port) {
        order(TRANSFER, new Wire.Writer().text(target).i32(port));
    }

    @Override
    @SuppressWarnings("unchecked")
    public <T> T getClientOption(ClientOption<T> option) {
        return (T) options.get(option);
    }

    @Override
    public @Nullable String getClientBrandName() {
        return brand.isEmpty() ? null : brand;
    }

    @Override
    public void storeCookie(NamespacedKey key, byte[] value) {
        if (value.length > MAX_COOKIE) {
            throw new IllegalArgumentException("Cookie value too large, must be smaller than 5120 bytes");
        }
        order(STORE_COOKIE, new Wire.Writer().text(key.asString()).bytes(value));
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
                    + profile.getName()));
        }
        return fresh;
    }

    @Override
    public void sendPluginMessage(Plugin source, String channel, byte[] message) {
        StandardMessenger.validatePluginMessage(Bukkit.getMessenger(), source, channel, message);
        order(MESSAGE, new Wire.Writer().text(channel).bytes(message));
    }

    /** Returns no channels, clients register theirs after they joined. */
    @Override
    public Set<String> getListeningPluginChannels() {
        return Set.of();
    }

    /** What Adventure can show before the join, which is resource packs. */
    private final class PackAudience implements Audience {

        @Override
        public void sendResourcePacks(ResourcePackRequest request) {
            packs.send(request);
        }

        @Override
        public void removeResourcePacks(UUID pack, UUID... others) {
            packs.pop(pack);
            for (UUID other : others) {
                packs.pop(other);
            }
        }

        @Override
        public void clearResourcePacks() {
            packs.pop(null);
        }
    }
}
