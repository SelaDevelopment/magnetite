// Magnetite's own connection listener under the Minecraft name, ahead of Mojang's jar. Not Mojang code.
package net.minecraft.server.network;

import dev.magnetite.bridge.net.PlayerChannels;
import io.netty.channel.ChannelFuture;
import java.net.InetSocketAddress;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import net.minecraft.network.Connection;

/** Holds the listening channel and the open connections. Rust owns the sockets. */
public class ServerConnectionListener {

    /** True while the server accepts connections. */
    public volatile boolean running = true;
    // Plugins swap both lists by reflection, so neither field is final.
    private List<ChannelFuture> channels;
    private List<Connection> connections;

    /** Creates the listener with the one listening channel. */
    @SuppressWarnings("unchecked")
    public ServerConnectionListener(InetSocketAddress local) {
        this.channels = Collections.synchronizedList(new ArrayList<>(List.of(PlayerChannels.listen(local))));
        // With Mojang's server jar every packet_handler is a Minecraft connection.
        this.connections = (List<Connection>) (List<?>) PlayerChannels.connections();
    }

    /** Returns the connections that passed the listening channel and are still open. */
    public List<Connection> getConnections() {
        return connections;
    }
}
