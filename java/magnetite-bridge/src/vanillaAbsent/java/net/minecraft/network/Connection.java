// Minecraft-free connection under the Minecraft name, used only without Mojang's server jar. Not Mojang code.
package net.minecraft.network;

import dev.magnetite.bridge.net.ConnectionHandler;
import io.netty.channel.Channel;
import io.netty.channel.ChannelHandlerContext;
import java.net.SocketAddress;
import org.jspecify.annotations.Nullable;

/** The packet handler of a channel, holding the channel the way packet plugins read it. */
public class Connection extends ConnectionHandler {

    /** The channel, plugins read it by reflection. */
    public volatile @Nullable Channel channel;
    /** The remote address. */
    public volatile @Nullable SocketAddress address;

    /** Makes a connection. */
    public Connection(@Nullable Channel channel) {
        this.channel = channel;
        this.address = channel == null ? null : channel.remoteAddress();
    }

    @Override
    public void channelActive(ChannelHandlerContext ctx) throws Exception {
        Channel active = ctx.channel();
        channel = active;
        address = active.remoteAddress();
        super.channelActive(ctx);
    }

    /** Returns the remote address. */
    public @Nullable SocketAddress getRemoteAddress() {
        return address;
    }

    /** Tells whether the channel is open. */
    public boolean isConnected() {
        Channel c = channel;
        return c != null && c.isOpen();
    }
}
