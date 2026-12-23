package dev.magnetite.bridge.net;

import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.util.ReferenceCountUtil;
import org.jspecify.annotations.Nullable;

/** The server end of a player pipeline. */
public class ConnectionHandler extends ChannelInboundHandlerAdapter {

    private volatile @Nullable PlayerChannel home;

    /** Creates the handler. */
    public ConnectionHandler() {
    }

    @Override
    public void handlerAdded(ChannelHandlerContext ctx) {
        if (ctx.channel() instanceof PlayerChannel channel) {
            home = channel;
        }
    }

    /** Returns the channel of the player. */
    public final @Nullable PlayerChannel playerChannel() {
        return home;
    }

    /** Hands the server a packet as if the client sent it. */
    protected final void receive(Object msg) {
        PlayerChannel channel = home;
        if (channel == null) {
            ReferenceCountUtil.release(msg);
        } else if (channel.eventLoop().inEventLoop()) {
            channel.toServer(msg);
        } else {
            channel.eventLoop().execute(() -> channel.toServer(msg));
        }
    }

    @Override
    public void channelRead(ChannelHandlerContext ctx, Object msg) {
        if (ctx.channel() instanceof PlayerChannel channel) {
            channel.toServer(msg);
        } else {
            ReferenceCountUtil.release(msg);
        }
    }

    @Override
    public void exceptionCaught(ChannelHandlerContext ctx, Throwable cause) {
        if (ctx.channel() instanceof PlayerChannel channel) {
            channel.fault(ctx, cause);
        } else {
            ctx.close();
        }
    }
}
