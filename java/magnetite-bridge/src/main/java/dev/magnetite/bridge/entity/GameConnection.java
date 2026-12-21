package dev.magnetite.bridge.entity;

import com.destroystokyo.paper.ClientOption;
import dev.magnetite.bridge.net.PlayerChannels;
import io.papermc.paper.connection.PaperCommonConnection;
import io.papermc.paper.connection.PlayerGameConnection;
import java.net.InetSocketAddress;
import java.net.SocketAddress;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CompletableFuture;
import net.kyori.adventure.text.Component;
import net.minecraft.server.network.ServerCommonPacketListenerImpl;
import org.bukkit.NamespacedKey;
import org.bukkit.ServerLinks;
import org.bukkit.entity.Player;
import org.bukkit.plugin.Plugin;
import org.jspecify.annotations.Nullable;

/** Paper game connection view of a player. */
final class GameConnection extends PaperCommonConnection<ServerCommonPacketListenerImpl>
        implements PlayerGameConnection {

    private final MagnetitePlayer player;

    GameConnection(MagnetitePlayer player) {
        super(PlayerChannels.playing(player));
        this.player = player;
    }

    @Override
    public boolean equals(@Nullable Object other) {
        return other instanceof GameConnection connection && connection.player.equals(player);
    }

    @Override
    public int hashCode() {
        return player.hashCode();
    }

    @Override
    public void disconnect(Component component) {
        player.kick(component);
    }

    @Override
    public boolean isConnected() {
        return player.isOnline();
    }

    @Override
    public boolean isTransferred() {
        return player.isTransferred();
    }

    @Override
    public SocketAddress getAddress() {
        return player.getAddress();
    }

    @Override
    public InetSocketAddress getClientAddress() {
        return player.getAddress();
    }

    @Override
    public @Nullable InetSocketAddress getVirtualHost() {
        return player.getVirtualHost();
    }

    @Override
    public @Nullable InetSocketAddress getHAProxyAddress() {
        return player.getHAProxyAddress();
    }

    @Override
    public void sendReportDetails(Map<String, String> details) {
        player.sendReportDetails(details);
    }

    @Override
    public void sendLinks(ServerLinks links) {
        player.sendLinks(links);
    }

    @Override
    public void transfer(String host, int port) {
        player.transfer(host, port);
    }

    @Override
    public <T> T getClientOption(ClientOption<T> type) {
        return player.getClientOption(type);
    }

    @Override
    public @Nullable String getClientBrandName() {
        return player.getClientBrandName();
    }

    @Override
    public void reenterConfiguration() {
        player.reenterConfiguration();
    }

    @Override
    public Player getPlayer() {
        return player;
    }

    @Override
    public CompletableFuture<byte[]> retrieveCookie(NamespacedKey key) {
        return player.retrieveCookie(key);
    }

    @Override
    public void storeCookie(NamespacedKey key, byte[] value) {
        player.storeCookie(key, value);
    }

    @Override
    public void sendPluginMessage(Plugin source, String channel, byte[] message) {
        player.sendPluginMessage(source, channel, message);
    }

    @Override
    public Set<String> getListeningPluginChannels() {
        return player.getListeningPluginChannels();
    }
}
