package dev.magnetite.bridge.net;

import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.util.ReferenceCountUtil;

/** The server end of a player pipeline, the handler named packet_handler. */
public class ConnectionHandler extends ChannelInboundHandlerAdapter {

    /** Creates the handler. */
    public ConnectionHandler() {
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
